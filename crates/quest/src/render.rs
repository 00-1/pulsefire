//! Multiview instanced renderer (Vulkan 1.1, one pass for both eyes).
//!
//! * 4x MSAA colour + reverse-Z depth in lazily allocated transient images
//!   (stay in tile memory on Adreno), resolved into the XR swapchain image.
//! * Five pipelines: opaque meshes (and flat tiles, seen from both sides), the ride (`terrain`, visible ranges of
//!   a static mesh), then the sky dome where nothing covers
//!   it, then additive depth-tested glow (no depth write, no full-screen
//!   post-processing). Every mesh is drawn instanced from a host-visible,
//!   persistently mapped buffer per frame in flight. Per-eye view-projection
//!   matrices go in push constants (128 bytes), indexed by gl_ViewIndex.
//! * Optional fixed foveation: the runtime's fragment density map
//!   (XR_FB_foveation_vulkan) as a 4th attachment referenced only through
//!   `VkRenderPassFragmentDensityMapCreateInfoEXT`. Off for lavapipe.

mod palette;
pub mod passes;
use ash::vk;

use crate::game::{Ground, Instance, Scene};
use crate::math::Mat4;
use crate::mesh::upload::Land;
use crate::mesh::{MeshId, MeshSet, Vertex, MESH_COUNT};
use crate::terrain::Piece;

pub const VIEW_COUNT: u32 = 2;
pub const SAMPLES: vk::SampleCountFlags = vk::SampleCountFlags::TYPE_4;
pub const MAX_INSTANCES: usize = 8192;
const RAMP_OFFSET: u64 = (MAX_INSTANCES * std::mem::size_of::<Instance>()) as u64;

/// What gives way first when a frame has too many instances: light, then
/// debris and words, and the solid things a player has to see last.
fn giving_way(mesh: usize) -> usize {
    match mesh {
        m if m == MeshId::Glow as usize => 4,
        m if m == MeshId::Beam as usize => 3,
        m if m == MeshId::Shock as usize => 2,
        m if m == MeshId::Tile as usize => 1,
        _ => 0,
    }
}

/// Where each mesh's instances go in the buffer as (first, count), how many
/// fit in all, and how many do not.
fn fit(lens: [usize; MESH_COUNT], cap: usize) -> ([(u32, u32); MESH_COUNT], usize, usize) {
    let mut take = [0; MESH_COUNT];
    let mut left = cap;
    for rank in 0..=4 {
        for m in (0..MESH_COUNT).filter(|&m| giving_way(m) == rank) {
            take[m] = lens[m].min(left);
            left -= take[m];
        }
    }
    let mut n = 0;
    let offsets = take.map(|len| {
        let at = n;
        n += len;
        (at as u32, len as u32)
    });
    (offsets, n, lens.iter().sum::<usize>() - n)
}
/// Fragment density map format (XR_FB_foveation_vulkan images are RG8).
pub const FDM_FORMAT: vk::Format = vk::Format::R8G8_UNORM;

type Res<T> = Result<T, String>;

fn ve(what: &'static str) -> impl Fn(vk::Result) -> String {
    move |e| format!("{what}: {e:?}")
}

struct Buffer {
    buf: vk::Buffer,
    mem: vk::DeviceMemory,
    ptr: *mut u8,
    size: u64,
}

impl Buffer {
    const NULL: Buffer = Buffer { buf: vk::Buffer::null(), mem: vk::DeviceMemory::null(), ptr: std::ptr::null_mut(), size: 0 };

    /// Free whatever was created (null handles are skipped by Vulkan).
    unsafe fn free(&self, d: &ash::Device) {
        if self.mem != vk::DeviceMemory::null() && !self.ptr.is_null() {
            d.unmap_memory(self.mem);
        }
        d.destroy_buffer(self.buf, None);
        d.free_memory(self.mem, None);
    }
}

#[derive(Default)]
struct Image {
    image: vk::Image,
    mem: vk::DeviceMemory,
    view: vk::ImageView,
}

impl Image {
    unsafe fn free(&self, d: &ash::Device) {
        d.destroy_image_view(self.view, None);
        d.destroy_image(self.image, None);
        d.free_memory(self.mem, None);
    }
}

/// Attachments and framebuffers for one swapchain. Owns its Vulkan objects:
/// dropping it destroys them, so the GPU must be done with them first (wait
/// for the queue to idle), and the device must still exist.
pub struct Targets {
    pub extent: vk::Extent2D,
    device: ash::Device,
    color: Image,
    depth: Image,
    per_image: Vec<PerImage>,
}

impl Drop for Targets {
    fn drop(&mut self) {
        let d = &self.device;
        unsafe {
            for p in &self.per_image {
                d.destroy_framebuffer(p.fb, None);
                d.destroy_image_view(p.view, None);
                if let Some(v) = p.fdm {
                    d.destroy_image_view(v, None);
                }
            }
            self.color.free(d);
            self.depth.free(d);
        }
    }
}

struct PerImage {
    /// Resolve target: the XR swapchain image.
    view: vk::ImageView,
    /// Fragment density map view when foveation is on.
    fdm: Option<vk::ImageView>,
    fb: vk::Framebuffer,
}

pub struct Renderer {
    device: ash::Device,
    mem_props: vk::PhysicalDeviceMemoryProperties,
    pub color_format: vk::Format,
    depth_format: vk::Format,
    render_pass: vk::RenderPass,
    /// Render pass carries a fragment density map attachment.
    pub fdm: bool,
    layout: vk::PipelineLayout,
    pipelines: [vk::Pipeline; PASSES.len()],
    #[cfg(feature = "desktop")]
    dither_reference: [vk::Pipeline; PASSES.len()],
    /// The shipping shaders with nothing culled ([`Renderer::swap_both_sides`]).
    #[cfg(feature = "desktop")]
    both_sides: [vk::Pipeline; PASSES.len()],
    #[cfg(feature = "desktop")]
    half: [vk::Pipeline; PASSES.len()],
    #[cfg(feature = "desktop")]
    reference_active: bool,
    vertices: Buffer,
    /// One per corner: a range of corners is the same range of indices.
    indices: Buffer,
    bases: Vec<i32>,
    ranges: [(u32, u32); MESH_COUNT],
    ground: Vec<Piece>,
    bounds: Vec<crate::ride_cull::Bounds>,
    blocks: Vec<crate::ride_cull::Partition>,
    ride_draws: Vec<crate::ride_cull::Draw>,
    instances: Vec<Buffer>,
    pub last_instances: usize,
    /// Ride pieces left out of that frame: neither eye could see them.
    pub last_culled: usize,
    /// Instances left out since start because the buffer was full.
    pub dropped: u32,
    /// Parts left out (GPU cost comparison on Quest).
    pub skip: passes::Skip,
    /// Percent of the targets' sides to draw (`quality::eye_rect`).
    pub percent: u32,
}

impl Renderer {
    /// # Safety
    /// `device` must be a valid device created from `pdev` on `instance`.
    /// With `fdm`, the device must have VK_EXT_fragment_density_map with the
    /// `fragmentDensityMap` and `fragmentDensityMapNonSubsampledImages`
    /// features enabled, and `make_targets` needs one density map per image.
    pub unsafe fn new(
        instance: &ash::Instance,
        device: &ash::Device,
        pdev: vk::PhysicalDevice,
        color_format: vk::Format,
        frames_in_flight: usize,
        fdm: bool,
    ) -> Res<Renderer> {
        Self::with_cache(instance, device, pdev, color_format, frames_in_flight, fdm, vk::PipelineCache::null())
    }

    /// [`Renderer::new`], its pipelines compiled through `cache` (may be null).
    ///
    /// # Safety
    /// As for [`Renderer::new`]. `cache` must belong to `device`.
    pub unsafe fn with_cache(
        instance: &ash::Instance,
        device: &ash::Device,
        pdev: vk::PhysicalDevice,
        color_format: vk::Format,
        frames_in_flight: usize,
        fdm: bool,
        cache: vk::PipelineCache,
    ) -> Res<Renderer> {
        let mem_props = instance.get_physical_device_memory_properties(pdev);
        // Match transient() for both eyes. Query before fixing the render pass
        // so an unsupported depth combination can fall through to the next.
        let supports = |format: vk::Format, usage: vk::ImageUsageFlags| -> Res<bool> {
            match instance.get_physical_device_image_format_properties(
                pdev,
                format,
                vk::ImageType::TYPE_2D,
                vk::ImageTiling::OPTIMAL,
                usage | vk::ImageUsageFlags::TRANSIENT_ATTACHMENT,
                vk::ImageCreateFlags::empty(),
            ) {
                Ok(props) => Ok(props.sample_counts.contains(SAMPLES) && props.max_array_layers >= VIEW_COUNT),
                Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED) => Ok(false),
                Err(e) => Err(format!("query transient format {}: {e:?}", format.as_raw())),
            }
        };
        if !supports(color_format, vk::ImageUsageFlags::COLOR_ATTACHMENT)? {
            return Err(format!("no stereo 4x MSAA support for colour format {}", color_format.as_raw()));
        }
        let mut depth = None;
        for format in [vk::Format::D32_SFLOAT, vk::Format::D16_UNORM, vk::Format::D24_UNORM_S8_UINT] {
            if supports(format, vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)? {
                depth = Some(format);
                break;
            }
        }
        let depth_format = depth.ok_or("no stereo 4x MSAA depth format")?;
        log::info!("renderer: colour {:?} depth {:?} msaa 4x fdm {fdm}", color_format.as_raw(), depth_format.as_raw());

        // Filled in step by step: an error drops the partial renderer, which
        // destroys what was created so far.
        let t0 = std::time::Instant::now();
        let meshes = MeshSet::build();
        let crate::mesh::upload::Upload { vertices, indices, mut bases } = crate::mesh::upload::build(&meshes);
        // Release expanded corners before allocating the GPU copies.
        let bounds = crate::ride_cull::bounds(&meshes);
        let blocks = crate::ride_cull::blocks(&meshes);
        drop(meshes.vertices);
        // Keep one binding. The terrain pipeline indexes the same buffer
        // in Land strides, so round its start up and rebase once at launch.
        let (models, land) = vertices.split_at(bases[0] as usize);
        let model_bytes = std::mem::size_of_val(models);
        let start = model_bytes.div_ceil(std::mem::size_of::<Land>());
        let vbytes = (start + land.len()) * std::mem::size_of::<Land>();
        for base in &mut bases {
            *base += start as i32 - models.len() as i32;
        }
        log::info!(
            "meshes: {} vertices for {} corners, {} KB in {:.1} ms",
            vertices.len(),
            indices.len(),
            (vbytes + std::mem::size_of_val(indices.as_slice())) >> 10,
            t0.elapsed().as_secs_f64() * 1e3
        );
        let mut r = Renderer {
            device: device.clone(),
            mem_props,
            color_format,
            depth_format,
            render_pass: vk::RenderPass::null(),
            fdm,
            layout: vk::PipelineLayout::null(),
            pipelines: [vk::Pipeline::null(); PASSES.len()],
            #[cfg(feature = "desktop")]
            dither_reference: [vk::Pipeline::null(); PASSES.len()],
            #[cfg(feature = "desktop")]
            both_sides: [vk::Pipeline::null(); PASSES.len()],
            #[cfg(feature = "desktop")]
            half: [vk::Pipeline::null(); PASSES.len()],
            #[cfg(feature = "desktop")]
            reference_active: false,
            vertices: Buffer::NULL,
            indices: Buffer::NULL,
            bases,
            ranges: meshes.ranges,
            ground: meshes.ground,
            bounds,
            blocks,
            ride_draws: Vec::with_capacity(MAX_INSTANCES + crate::ride_cull::EXTRA),
            instances: Vec::with_capacity(frames_in_flight),
            last_instances: 0,
            last_culled: 0,
            dropped: 0,
            skip: passes::Skip::default(),
            percent: 100,
        };
        r.render_pass = make_render_pass(device, color_format, depth_format, fdm)?;
        r.layout = device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&[vk::PushConstantRange {
                    stage_flags: vk::ShaderStageFlags::VERTEX,
                    offset: 0,
                    size: 128,
                }]),
                None,
            )
            .map_err(ve("pipeline layout"))?;
        let t0 = std::time::Instant::now();
        for pass in PASSES {
            r.pipelines[pass as usize] = make_pipeline(device, cache, r.render_pass, r.layout, pass, Build::Shipping, true)?;
        }
        log::info!("pipelines: {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);

        r.vertices = make_buffer(device, &mem_props, vbytes as u64, vk::BufferUsageFlags::VERTEX_BUFFER)?;
        std::ptr::copy_nonoverlapping(models.as_ptr() as *const u8, r.vertices.ptr, model_bytes);
        let dst = r.vertices.ptr.cast::<Land>().add(start);
        for (i, &v) in land.iter().enumerate() {
            dst.add(i).write(Land::from(v));
        }
        drop(vertices);
        let xbytes = std::mem::size_of_val(indices.as_slice());
        r.indices = make_buffer(device, &mem_props, xbytes as u64, vk::BufferUsageFlags::INDEX_BUFFER)?;
        std::ptr::copy_nonoverlapping(indices.as_ptr() as *const u8, r.indices.ptr, xbytes);
        drop(indices);
        let ibytes = RAMP_OFFSET + std::mem::size_of::<palette::Ramp>() as u64;
        for _ in 0..frames_in_flight {
            r.instances.push(make_buffer(device, &mem_props, ibytes, vk::BufferUsageFlags::VERTEX_BUFFER)?);
        }
        Ok(r)
    }

    /// Swap between the shipping shaders and their pre-Bayer versions.
    /// Build the reference pipelines only on the first screenshot comparison.
    #[cfg(feature = "desktop")]
    pub fn swap_dither_reference(&mut self) -> Res<()> {
        for (other, pass) in self.dither_reference.iter_mut().zip(PASSES) {
            if *other == vk::Pipeline::null() {
                *other = unsafe { make_pipeline(&self.device, vk::PipelineCache::null(), self.render_pass, self.layout, pass, Build::Undithered, true)? };
            }
        }
        for (other, pass) in self.dither_reference.iter_mut().zip(PASSES) {
            std::mem::swap(other, &mut self.pipelines[pass as usize]);
        }
        self.reference_active = !self.reference_active;
        Ok(())
    }

    /// Swap between the shipping shaders and the same ones working in real 16
    /// bits where they say `mediump`. False if this build has none.
    #[cfg(feature = "desktop")]
    pub fn swap_half(&mut self) -> Res<bool> {
        for (other, pass) in self.half.iter_mut().zip(PASSES) {
            if *other == vk::Pipeline::null() {
                *other = unsafe { make_pipeline(&self.device, vk::PipelineCache::null(), self.render_pass, self.layout, pass, Build::Half, true)? };
            }
        }
        for (other, pass) in self.half.iter_mut().zip(PASSES) {
            std::mem::swap(other, &mut self.pipelines[pass as usize]);
        }
        Ok(cfg!(real_half))
    }

    /// Swap between skipping the faces turned away and drawing every one.
    #[cfg(feature = "desktop")]
    pub fn swap_both_sides(&mut self) -> Res<()> {
        for (other, pass) in self.both_sides.iter_mut().zip(PASSES) {
            if *other == vk::Pipeline::null() {
                *other = unsafe { make_pipeline(&self.device, vk::PipelineCache::null(), self.render_pass, self.layout, pass, Build::Shipping, false)? };
            }
        }
        for (other, pass) in self.both_sides.iter_mut().zip(PASSES) {
            std::mem::swap(other, &mut self.pipelines[pass as usize]);
        }
        Ok(())
    }

    /// Create attachments and framebuffers for the swapchain's images.
    ///
    /// # Safety
    /// `images` must be the XR swapchain's images (2 array layers, `color_format`).
    /// `density_maps` must be empty without `fdm`, else hold each image's
    /// runtime-owned density map (`FDM_FORMAT`, in
    /// FRAGMENT_DENSITY_MAP_OPTIMAL layout).
    pub unsafe fn make_targets(&self, images: &[vk::Image], density_maps: &[vk::Image], extent: vk::Extent2D) -> Res<Targets> {
        let d = &self.device;
        if density_maps.len() != if self.fdm { images.len() } else { 0 } {
            return Err(format!("{} density maps for {} images (fdm {})", density_maps.len(), images.len(), self.fdm));
        }
        // Filled in step by step: an error drops the partial targets, which
        // destroy what was created so far.
        let mut t = Targets { extent, device: d.clone(), color: Image::default(), depth: Image::default(), per_image: Vec::with_capacity(images.len()) };
        t.color = self.transient(self.color_format, vk::ImageUsageFlags::COLOR_ATTACHMENT, vk::ImageAspectFlags::COLOR, extent)?;
        t.depth = self.transient(
            self.depth_format,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
            if self.depth_format == vk::Format::D24_UNORM_S8_UINT {
                vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL
            } else {
                vk::ImageAspectFlags::DEPTH
            },
            extent,
        )?;
        for (i, &img) in images.iter().enumerate() {
            let view = d
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(img)
                        .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                        .format(self.color_format)
                        .subresource_range(range(vk::ImageAspectFlags::COLOR)),
                    None,
                )
                .map_err(ve("resolve view"))?;
            // Owned by `t` from here on (null until created).
            t.per_image.push(PerImage { view, fdm: None, fb: vk::Framebuffer::null() });
            let fdm = match density_maps.get(i) {
                Some(&map) => Some(
                    d.create_image_view(
                        &vk::ImageViewCreateInfo::default()
                            .image(map)
                            .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                            .format(FDM_FORMAT)
                            .subresource_range(range(vk::ImageAspectFlags::COLOR)),
                        None,
                    )
                    .map_err(ve("density map view"))?,
                ),
                None => None,
            };
            t.per_image[i].fdm = fdm;
            let mut attachments = vec![t.color.view, t.depth.view, view];
            attachments.extend(fdm);
            let fb = d
                .create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(self.render_pass)
                        .attachments(&attachments)
                        .width(extent.width)
                        .height(extent.height)
                        .layers(1),
                    None,
                )
                .map_err(ve("framebuffer"))?;
            t.per_image[i].fb = fb;
        }
        Ok(t)
    }

    unsafe fn transient(
        &self,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
        extent: vk::Extent2D,
    ) -> Res<Image> {
        let d = &self.device;
        let image = d
            .create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 })
                    .mip_levels(1)
                    .array_layers(VIEW_COUNT)
                    .samples(SAMPLES)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage | vk::ImageUsageFlags::TRANSIENT_ATTACHMENT)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )
            .map_err(ve("transient image"))?;
        let mut img = Image { image, ..Default::default() };
        let rest = (|| -> Res<()> {
            let req = d.get_image_memory_requirements(image);
            let ty = find_memory(&self.mem_props, req.memory_type_bits, vk::MemoryPropertyFlags::LAZILY_ALLOCATED)
                .or_else(|| find_memory(&self.mem_props, req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL))
                .ok_or("no memory for transient image")?;
            // Memory that a tiled GPU never fills. Without it, both eyes' MSAA
            // images cost the RAM they claim.
            let lazy = self.mem_props.memory_types[ty as usize].property_flags.contains(vk::MemoryPropertyFlags::LAZILY_ALLOCATED);
            log::info!("transient image: {} MB, {}", req.size >> 20, if lazy { "lazy" } else { "in RAM" });
            img.mem = d
                .allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)
                .map_err(ve("transient memory"))?;
            d.bind_image_memory(image, img.mem, 0).map_err(ve("bind transient"))?;
            img.view = d
                .create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                    .format(format)
                    .subresource_range(range(aspect)),
                None,
            )
            .map_err(ve("transient view"))?;
            Ok(())
        })();
        match rest {
            Ok(()) => Ok(img),
            Err(e) => {
                img.free(d);
                Err(e)
            }
        }
    }

    /// Record one multiview frame into `cmd` (already begun).
    ///
    /// # Safety
    /// `slot`'s previous submission must have completed (fence waited).
    pub unsafe fn record(
        &mut self,
        cmd: vk::CommandBuffer,
        slot: usize,
        targets: &Targets,
        image: usize,
        scene: &Scene,
        view_proj: &[Mat4; 2],
        clear: [f32; 4],
    ) {
        let d = &self.device;
        // Upload instances, grouped per mesh.
        let buf = &self.instances[slot];
        let dst = buf.ptr as *mut Instance;
        let (offsets, mut n, mut dropped) = {
            // Over the cap, lose some effects rather than the ground.
            let ride = if self.skip.land { 0 } else { scene.ground.len().min(MAX_INSTANCES) };
            fit(scene.lists.each_ref().map(|l| l.len()), MAX_INSTANCES - ride)
        };
        for (list, (at, take)) in scene.lists.iter().zip(offsets) {
            std::ptr::copy_nonoverlapping(list.as_ptr(), dst.add(at as usize), take as usize);
        }
        // The ride's pieces follow the meshes.
        let mut extra = crate::ride_cull::EXTRA;
        self.ride_draws.clear();
        self.last_culled = 0;
        if !self.skip.land && !scene.ground.is_empty() {
            let stereo = crate::ride_cull::Stereo::new(view_proj);
            for g in &scene.ground {
                let i = usize::from(g.piece);
                let seen = stereo.visible(&self.bounds, g);
                if seen && n == MAX_INSTANCES {
                    dropped += 1;
                } else if seen
                    && stereo.append(&mut self.ride_draws, &mut extra, n as u32, g, self.ground[i], self.blocks.get(i))
                {
                    #[cfg(feature = "desktop")]
                    let reference = self.reference_active;
                    #[cfg(not(feature = "desktop"))]
                    let reference = false;
                    dst.add(n).write(if reference { g.inst } else { palette::orient(g.inst) });
                    n += 1;
                } else {
                    self.last_culled += 1;
                }
            }
        }
        if !self.ride_draws.is_empty() {
            // Land and movers share lighting. Offset, roll, beat lines and glint vary.
            let first = &scene.ground[0].inst;
            debug_assert!(scene.ground.iter().all(|g| palette::ramp(&g.inst) == palette::ramp(first)));
            dst.add(MAX_INSTANCES).cast::<palette::Ramp>().write(palette::ramp(first));
        }
        self.last_instances = n;
        self.dropped = self.dropped.saturating_add(dropped as u32);
        debug_assert!(n <= MAX_INSTANCES && RAMP_OFFSET + std::mem::size_of::<palette::Ramp>() as u64 <= buf.size);

        let clears = [
            vk::ClearValue { color: vk::ClearColorValue { float32: clear } },
            vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 0.0, stencil: 0 } },
            vk::ClearValue { color: vk::ClearColorValue { float32: clear } },
        ];
        let [x, y, width, height] = crate::quality::eye_rect(targets.extent.width, targets.extent.height, self.percent);
        let area = vk::Rect2D { offset: vk::Offset2D { x: x as i32, y: y as i32 }, extent: vk::Extent2D { width, height } };
        d.cmd_begin_render_pass(
            cmd,
            &vk::RenderPassBeginInfo::default()
                .render_pass(self.render_pass)
                .framebuffer(targets.per_image[image].fb)
                .render_area(area)
                .clear_values(&clears),
            vk::SubpassContents::INLINE,
        );
        d.cmd_set_viewport(
            cmd,
            0,
            &[vk::Viewport { x: x as f32, y: y as f32, width: width as f32, height: height as f32, min_depth: 0.0, max_depth: 1.0 }],
        );
        d.cmd_set_scissor(cmd, 0, &[area]);
        let pc: &[u8] = std::slice::from_raw_parts(view_proj.as_ptr() as *const u8, 128);
        d.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::VERTEX, 0, pc);
        d.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.buf, buf.buf, buf.buf], &[0, 0, RAMP_OFFSET]);
        d.cmd_bind_index_buffer(cmd, self.indices.buf, 0, vk::IndexType::UINT16);
        // Everything solid, the land, the sky, then what adds light: one bind each.
        let mut bound = None;
        let in_pass = |p: Pass| (0..MESH_COUNT).filter(move |&m| pass_of(m) == p);
        for m in in_pass(Pass::Opaque).chain(in_pass(Pass::Card)).chain(in_pass(Pass::Sky)).chain(in_pass(Pass::Glow)) {
            let (first_inst, count) = offsets[m];
            // Behind everything opaque, before the sky that fills the rest.
            if m == MeshId::Sky as usize && !self.ride_draws.is_empty() {
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines[Pass::Ground as usize]);
                bound = Some(Pass::Ground);
                for draw in &self.ride_draws {
                    d.cmd_draw_indexed(cmd, draw.count, draw.instances, draw.first, self.bases[draw.piece as usize], draw.at);
                }
            }
            if count == 0 {
                continue;
            }
            let pass = pass_of(m);
            if (pass == Pass::Sky && self.skip.sky) || (pass == Pass::Glow && self.skip.glow) {
                continue;
            }
            if bound != Some(pass) {
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines[pass as usize]);
                bound = Some(pass);
            }
            let (first, corners) = self.ranges[m];
            if pass == Pass::Sky {
                // One sky in play, one of each kind in the warm-up.
                for (at, sky) in (first_inst..first_inst + count).zip(&scene.lists[m]) {
                    if crate::scenery::is_aurora(sky.rot) {
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines[Pass::Aurora as usize]);
                        bound = Some(Pass::Aurora);
                    }
                    d.cmd_draw_indexed(cmd, corners, 1, first, 0, at);
                }
                continue;
            }
            d.cmd_draw_indexed(cmd, corners, count, first, 0, first_inst);
        }
        d.cmd_end_render_pass(cmd);
    }

}

/// One of every mesh in front of the eyes, so drawing it uses every pipeline.
/// For a draw nobody sees, before the first frame.
pub fn warm_scene() -> Scene {
    let mut scene = Scene::default();
    for (m, list) in scene.lists.iter_mut().enumerate() {
        // Dim on purpose; the sky reads these as its colours and sun direction.
        let x = m as f32 - MESH_COUNT as f32 / 2.0;
        list.push(Instance { pos: [x, 0.0, -5.0, 0.0], scale: [1.0, 1.0, 1.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0], color: [0.0, 0.0, -1.0, 0.0] });
    }
    let mut lights = scene.lists[MeshId::Sky as usize][0];
    lights.rot = crate::scenery::weather(1, 0.0);
    scene.lists[MeshId::Sky as usize].push(lights);
    // Keep the warm-up piece inside the frustum after ride culling.
    let inst = Instance { pos: [0., 0., -24., 0.], ..Instance::default() };
    scene.ground.push(Ground { piece: 0, behind: true, inst });
    scene
}

/// Dropping the renderer destroys its pipeline and buffers: the GPU must be
/// done with them (queue idle) and the device must still exist.
impl Drop for Renderer {
    fn drop(&mut self) {
        let d = &self.device;
        unsafe {
            for b in self.instances.iter().chain([&self.vertices, &self.indices]) {
                b.free(d);
            }
            for p in self.pipelines {
                d.destroy_pipeline(p, None);
            }
            #[cfg(feature = "desktop")]
            for p in self.dither_reference.into_iter().chain(self.both_sides).chain(self.half) {
                d.destroy_pipeline(p, None);
            }
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_render_pass(self.render_pass, None);
        }
    }
}

fn range(aspect: vk::ImageAspectFlags) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange { aspect_mask: aspect, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: VIEW_COUNT }
}

fn find_memory(props: &vk::PhysicalDeviceMemoryProperties, bits: u32, flags: vk::MemoryPropertyFlags) -> Option<u32> {
    (0..props.memory_type_count).find(|&i| bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(flags))
}

unsafe fn make_buffer(
    d: &ash::Device,
    props: &vk::PhysicalDeviceMemoryProperties,
    size: u64,
    usage: vk::BufferUsageFlags,
) -> Res<Buffer> {
    let buf = d
        .create_buffer(&vk::BufferCreateInfo::default().size(size).usage(usage).sharing_mode(vk::SharingMode::EXCLUSIVE), None)
        .map_err(ve("buffer"))?;
    let mut b = Buffer { buf, size, ..Buffer::NULL };
    let rest = (|| -> Res<()> {
        let req = d.get_buffer_memory_requirements(buf);
        let ty = find_memory(props, req.memory_type_bits, vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT)
            .ok_or("no host-visible memory")?;
        b.mem = d
            .allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)
            .map_err(ve("buffer memory"))?;
        d.bind_buffer_memory(buf, b.mem, 0).map_err(ve("bind buffer"))?;
        b.ptr = d.map_memory(b.mem, 0, size, vk::MemoryMapFlags::empty()).map_err(ve("map"))? as *mut u8;
        Ok(())
    })();
    match rest {
        Ok(()) => Ok(b),
        Err(e) => {
            b.free(d);
            Err(e)
        }
    }
}

unsafe fn make_render_pass(d: &ash::Device, color: vk::Format, depth: vk::Format, fdm: bool) -> Res<vk::RenderPass> {
    let mut attachments = vec![
        // 0: MSAA colour, never stored (tile memory only).
        vk::AttachmentDescription {
            format: color,
            samples: SAMPLES,
            load_op: vk::AttachmentLoadOp::CLEAR,
            store_op: vk::AttachmentStoreOp::DONT_CARE,
            stencil_load_op: vk::AttachmentLoadOp::DONT_CARE,
            stencil_store_op: vk::AttachmentStoreOp::DONT_CARE,
            initial_layout: vk::ImageLayout::UNDEFINED,
            final_layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            ..Default::default()
        },
        // 1: MSAA depth, never stored.
        vk::AttachmentDescription {
            format: depth,
            samples: SAMPLES,
            load_op: vk::AttachmentLoadOp::CLEAR,
            store_op: vk::AttachmentStoreOp::DONT_CARE,
            stencil_load_op: vk::AttachmentLoadOp::DONT_CARE,
            stencil_store_op: vk::AttachmentStoreOp::DONT_CARE,
            initial_layout: vk::ImageLayout::UNDEFINED,
            final_layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
            ..Default::default()
        },
        // 2: resolve target = XR swapchain image.
        vk::AttachmentDescription {
            format: color,
            samples: vk::SampleCountFlags::TYPE_1,
            load_op: vk::AttachmentLoadOp::DONT_CARE,
            store_op: vk::AttachmentStoreOp::STORE,
            stencil_load_op: vk::AttachmentLoadOp::DONT_CARE,
            stencil_store_op: vk::AttachmentStoreOp::DONT_CARE,
            initial_layout: vk::ImageLayout::UNDEFINED,
            final_layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            ..Default::default()
        },
    ];
    if fdm {
        // 3: fragment density map, read by the rasteriser only. Never in a
        // subpass (VUID-02548); load LOAD/DONT_CARE, store DONT_CARE.
        attachments.push(vk::AttachmentDescription {
            format: FDM_FORMAT,
            samples: vk::SampleCountFlags::TYPE_1,
            load_op: vk::AttachmentLoadOp::DONT_CARE,
            store_op: vk::AttachmentStoreOp::DONT_CARE,
            stencil_load_op: vk::AttachmentLoadOp::DONT_CARE,
            stencil_store_op: vk::AttachmentStoreOp::DONT_CARE,
            initial_layout: vk::ImageLayout::FRAGMENT_DENSITY_MAP_OPTIMAL_EXT,
            final_layout: vk::ImageLayout::FRAGMENT_DENSITY_MAP_OPTIMAL_EXT,
            ..Default::default()
        });
    }
    let color_ref = [vk::AttachmentReference { attachment: 0, layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL }];
    let depth_ref = vk::AttachmentReference { attachment: 1, layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL };
    let resolve_ref = [vk::AttachmentReference { attachment: 2, layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL }];
    let subpass = vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_ref)
        .depth_stencil_attachment(&depth_ref)
        .resolve_attachments(&resolve_ref);
    let stages = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
        | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
    let writes = vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE;
    // Previous frame's attachment writes (shared transient images) complete
    // before this frame's clears.
    let deps = [vk::SubpassDependency {
        src_subpass: vk::SUBPASS_EXTERNAL,
        dst_subpass: 0,
        src_stage_mask: stages,
        dst_stage_mask: stages,
        src_access_mask: writes,
        dst_access_mask: writes | vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ,
        ..Default::default()
    }];
    let mask = [!(!0u32 << VIEW_COUNT)];
    let mut mv = vk::RenderPassMultiviewCreateInfo::default().view_masks(&mask).correlation_masks(&mask);
    let mut density = vk::RenderPassFragmentDensityMapCreateInfoEXT::default().fragment_density_map_attachment(
        vk::AttachmentReference { attachment: 3, layout: vk::ImageLayout::FRAGMENT_DENSITY_MAP_OPTIMAL_EXT },
    );
    let mut info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(std::slice::from_ref(&subpass))
        .dependencies(&deps)
        .push_next(&mut mv);
    if fdm {
        info = info.push_next(&mut density);
    }
    d.create_render_pass(&info, None).map_err(ve("render pass"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    /// Closed meshes: faces turned away are skipped.
    Opaque = 0,
    Sky = 1,
    Glow = 2,
    /// The ride (`terrain`): its own shaders, depth as for the meshes.
    Ground = 3,
    /// As [`Pass::Opaque`], but seen from both sides: a flat tile that
    /// tumbles has no other face to show.
    Card = 4,
    /// [`Pass::Sky`] with northern lights for clouds. Apart, as a compiler
    /// may work out both sides of a choice for every pixel.
    Aurora = 5,
}

const PASSES: [Pass; 6] = [Pass::Opaque, Pass::Card, Pass::Sky, Pass::Aurora, Pass::Glow, Pass::Ground];

/// Which build of the shaders a pipeline is made from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Build {
    Shipping,
    /// From before the dots, for pictures side by side.
    #[cfg(feature = "desktop")]
    Undithered,
    /// The shipping ones with `mediump` taken at its word: 16 bits.
    #[cfg(feature = "desktop")]
    Half,
}

impl Pass {
    fn solid(self) -> bool {
        matches!(self, Pass::Opaque | Pass::Card)
    }
    /// The meshes wind counter-clockwise seen from outside (tests in `mesh`
    /// and `terrain`), and `math::projection` keeps that on the screen.
    fn cull(self) -> vk::CullModeFlags {
        match self {
            Pass::Opaque | Pass::Ground => vk::CullModeFlags::BACK,
            Pass::Card | Pass::Sky | Pass::Aurora | Pass::Glow => vk::CullModeFlags::NONE,
        }
    }
}

fn pass_of(mesh: usize) -> Pass {
    if mesh == MeshId::Sky as usize {
        Pass::Sky
    } else if crate::mesh::is_glow(mesh) {
        Pass::Glow
    } else if mesh == MeshId::Tile as usize {
        Pass::Card
    } else {
        Pass::Opaque
    }
}

macro_rules! shader {
    ($name:literal) => {
        spirv(include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv")))
    };
}

unsafe fn make_pipeline(d: &ash::Device, cache: vk::PipelineCache, render_pass: vk::RenderPass, layout: vk::PipelineLayout, pass: Pass, build: Build, cull: bool) -> Res<vk::Pipeline> {
    let (vert, frag) = match pass {
        Pass::Opaque | Pass::Card => (shader!("scene.vert"), shader!("scene.frag")),
        Pass::Sky | Pass::Aurora => (shader!("sky.vert"), shader!("sky.frag")),
        Pass::Glow => (shader!("glow.vert"), shader!("glow.frag")),
        Pass::Ground => (shader!("terrain.vert"), shader!("terrain.frag")),
    };
    #[cfg(feature = "desktop")]
    let (vert, frag) = match (build, pass) {
        (Build::Shipping, _) => (vert, frag),
        (Build::Undithered, Pass::Opaque | Pass::Card) => (shader!("before-scene.vert"), shader!("before-scene.frag")),
        (Build::Undithered, Pass::Glow) => (vert, shader!("before-glow.frag")),
        (Build::Undithered, Pass::Sky | Pass::Aurora) => (vert, shader!("before-sky.frag")),
        (Build::Undithered, Pass::Ground) => (shader!("before-terrain.vert"), shader!("before-terrain.frag")),
        (Build::Half, Pass::Opaque | Pass::Card) => (vert, shader!("half-scene.frag")),
        (Build::Half, Pass::Glow) => (vert, shader!("half-glow.frag")),
        (Build::Half, Pass::Sky | Pass::Aurora) => (vert, shader!("half-sky.frag")),
        (Build::Half, Pass::Ground) => (vert, shader!("half-terrain.frag")),
    };
    let vs = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&vert), None).map_err(ve("vs"))?;
    let fs = match d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&frag), None) {
        Ok(fs) => fs,
        Err(e) => {
            d.destroy_shader_module(vs, None);
            return Err(ve("fs")(e));
        }
    };
    // `AURORA` in sky.frag. The other shaders have no constant 0.
    let aurora = vk::Bool32::from(pass == Pass::Aurora).to_ne_bytes();
    let entries = [vk::SpecializationMapEntry { constant_id: 0, offset: 0, size: aurora.len() }];
    let choice = vk::SpecializationInfo::default().map_entries(&entries).data(&aurora);
    let stages = [
        vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(vs).name(c"main"),
        vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(fs).name(c"main").specialization_info(&choice),
    ];
    let ground = pass == Pass::Ground;
    let stride = if ground { std::mem::size_of::<Land>() } else { std::mem::size_of::<Vertex>() };
    #[cfg(feature = "desktop")]
    let shared = ground && build != Build::Undithered;
    #[cfg(not(feature = "desktop"))]
    let (shared, Build::Shipping) = (ground, build);
    let bindings = [
        vk::VertexInputBindingDescription { binding: 0, stride: stride as u32, input_rate: vk::VertexInputRate::VERTEX },
        vk::VertexInputBindingDescription { binding: 1, stride: std::mem::size_of::<Instance>() as u32, input_rate: vk::VertexInputRate::INSTANCE },
        // Zero stride broadcasts the same palette at every firstInstance.
        vk::VertexInputBindingDescription { binding: 2, stride: 0, input_rate: vk::VertexInputRate::INSTANCE },
    ];
    let f3 = vk::Format::R32G32B32_SFLOAT;
    let f4 = vk::Format::R32G32B32A32_SFLOAT;
    // The reference shader still consumes the original four instance vectors.
    let attrs: [_; 13] = std::array::from_fn(|i| {
        let location = i as u32;
        let (binding, format, offset) = match location {
            0 => (0, f3, 0),
            1 => (0, if ground { vk::Format::R32_UINT } else { f3 }, 12),
            3 if shared => (1, f4, 48),
            12 if shared => (1, f4, 16),
            4.. if shared => (2, f4, (location - 4) * 16),
            _ => (1, f4, (location - 2) * 16),
        };
        vk::VertexInputAttributeDescription { location, binding, format, offset }
    });
    let vi = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&bindings[..2 + usize::from(shared)])
        .vertex_attribute_descriptions(if shared { &attrs } else { &attrs[..6] });
    let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
    let rs = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(if cull { pass.cull() } else { vk::CullModeFlags::NONE })
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(SAMPLES);
    let ds = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(pass.solid() || pass == Pass::Ground)
        .depth_compare_op(vk::CompareOp::GREATER_OR_EQUAL);
    let blend = [vk::PipelineColorBlendAttachmentState {
        blend_enable: if pass == Pass::Glow { vk::TRUE } else { vk::FALSE },
        src_color_blend_factor: vk::BlendFactor::ONE,
        dst_color_blend_factor: vk::BlendFactor::ONE,
        color_blend_op: vk::BlendOp::ADD,
        // Alpha stays what the opaque passes wrote.
        src_alpha_blend_factor: vk::BlendFactor::ZERO,
        dst_alpha_blend_factor: vk::BlendFactor::ONE,
        alpha_blend_op: vk::BlendOp::ADD,
        color_write_mask: vk::ColorComponentFlags::RGBA,
    }];
    let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
    let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dy = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);
    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vi)
        .input_assembly_state(&ia)
        .viewport_state(&vp)
        .rasterization_state(&rs)
        .multisample_state(&ms)
        .depth_stencil_state(&ds)
        .color_blend_state(&cb)
        .dynamic_state(&dy)
        .layout(layout)
        .render_pass(render_pass)
        .subpass(0);
    let p = d.create_graphics_pipelines(cache, &[info], None);
    d.destroy_shader_module(vs, None);
    d.destroy_shader_module(fs, None);
    // On failure the returned handles are null (nothing to destroy).
    Ok(p.map_err(|(_, e)| format!("pipeline: {e:?}"))?[0])
}

fn spirv(bytes: &[u8]) -> Vec<u32> {
    assert!(bytes.len() % 4 == 0);
    bytes.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instances_past_the_cap_are_counted() {
        let mut lens = [0; MESH_COUNT];
        lens[0] = 10;
        lens[2] = MAX_INSTANCES - 10;
        let (at, n, dropped) = fit(lens, MAX_INSTANCES);
        assert_eq!((at[0], at[2], n, dropped), ((0, 10), (10, MAX_INSTANCES as u32 - 10), MAX_INSTANCES, 0));
        // One cube too many, then a whole list with no room left.
        lens[2] += 1;
        lens[3] = 5;
        let (at, n, dropped) = fit(lens, MAX_INSTANCES);
        assert_eq!((at[2], at[3], n, dropped), ((10, MAX_INSTANCES as u32 - 10), (MAX_INSTANCES as u32, 0), MAX_INSTANCES, 6));
        // Room kept for the ride comes out of the last lists.
        let (at, n, dropped) = fit(lens, MAX_INSTANCES - 100);
        assert_eq!((at[0], at[2].1, n, dropped), ((0, 10), MAX_INSTANCES as u32 - 110, MAX_INSTANCES - 100, 106));
        // Targets are kept, light goes first.
        let mut lens = [0; MESH_COUNT];
        lens[MeshId::Glow as usize] = 50;
        lens[MeshId::Tile as usize] = MAX_INSTANCES;
        lens[MESH_COUNT - 1] = 10;
        let (at, n, dropped) = fit(lens, MAX_INSTANCES);
        assert_eq!((at[MeshId::Glow as usize].1, at[MESH_COUNT - 1], n, dropped), (0, (MAX_INSTANCES as u32 - 10, 10), MAX_INSTANCES, 60));
    }

    #[test]
    fn no_room_and_too_many_targets_drop_instances_but_count_them() {
        let mut lens = [3; MESH_COUNT];
        let (at, n, dropped) = fit(lens, 0);
        assert!(at.iter().all(|&(first, len)| (first, len) == (0, 0)));
        assert_eq!((n, dropped), (0, 3 * MESH_COUNT));
        // Nothing but things that never give way: the last lists lose.
        lens = std::array::from_fn(|m| if giving_way(m) == 0 { MAX_INSTANCES / 4 } else { 0 });
        let (at, n, dropped) = fit(lens, MAX_INSTANCES);
        assert_eq!((n, n + dropped), (MAX_INSTANCES, lens.iter().sum()));
        let short: Vec<usize> = (0..MESH_COUNT).filter(|&m| (at[m].1 as usize) < lens[m]).collect();
        let kept = (0..MESH_COUNT).filter(|&m| at[m].1 > 0).max().unwrap();
        assert!(short.iter().all(|&m| m >= kept), "{short:?} {kept}");
    }

    #[test]
    fn a_full_list_stays_its_size_and_counts_the_rest() {
        let mut s = crate::game::Scene::default();
        let cube = MeshId::Cube as usize;
        let room = s.lists[cube].capacity();
        for _ in 0..room + 3 {
            s.push(MeshId::Cube, [0.0; 3], [1.0; 3], crate::math::QUAT_ID, [1.0; 4]);
        }
        assert_eq!((s.lists[cube].len(), s.lists[cube].capacity(), s.over), (room, room, 3));
    }

    #[test]
    fn the_warm_up_draws_with_every_pipeline() {
        let scene = warm_scene();
        for pass in PASSES.into_iter().filter(|&p| p != Pass::Ground && p != Pass::Aurora) {
            assert!((0..MESH_COUNT).any(|m| pass_of(m) == pass && !scene.lists[m].is_empty()), "{pass:?}");
        }
        // The last sky is the one with the lights: its pipeline stays bound.
        let skies: Vec<bool> = scene.lists[MeshId::Sky as usize].iter().map(|s| crate::scenery::is_aurora(s.rot)).collect();
        assert_eq!(skies, [false, true]);
        assert!(scene.lists.iter().enumerate().all(|(m, l)| m == MeshId::Sky as usize || l.len() == 1) && scene.ground.len() == 1);
    }
}

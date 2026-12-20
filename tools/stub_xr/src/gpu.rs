//! Vulkan: the game's own instance and device, and images it can draw into.

use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

use ash::vk::{self, Handle as _};
use openxr_sys as sys;
use sys::platform::{VkGetInstanceProcAddr, VkInstance, VkPhysicalDevice, VkResult};
use sys::{Handle, Result as R};

use crate::state::{state, Gpu, State, Swapchain};

/// `vkGetInstanceProcAddr` as the game gave it.
static LOADER: AtomicUsize = AtomicUsize::new(0);
const IMAGES: u32 = 3;

unsafe fn vk_fn<T: Copy>(get: VkGetInstanceProcAddr, instance: VkInstance, name: &std::ffi::CStr) -> Option<T> {
    const { assert!(std::mem::size_of::<T>() == std::mem::size_of::<usize>()) };
    let f = get(instance, name.as_ptr() as *const c_char)?;
    Some(std::mem::transmute_copy(&f))
}

fn loader() -> Option<VkGetInstanceProcAddr> {
    let p = LOADER.load(Ordering::Acquire);
    // SAFETY: only ever stored from a function of this type.
    (p != 0).then(|| unsafe { std::mem::transmute::<usize, VkGetInstanceProcAddr>(p) })
}

pub unsafe extern "system" fn requirements(_: sys::Instance, _: sys::SystemId, out: *mut sys::GraphicsRequirementsVulkanKHR) -> R {
    (*out).min_api_version_supported = sys::Version::new(1, 0, 0);
    (*out).max_api_version_supported = sys::Version::new(1, 3, 0);
    R::SUCCESS
}

pub unsafe extern "system" fn create_instance(_: sys::Instance, info: *const sys::VulkanInstanceCreateInfoKHR, out: *mut VkInstance, result: *mut VkResult) -> R {
    let Some(get) = (*info).pfn_get_instance_proc_addr else { return R::ERROR_VALIDATION_FAILURE };
    LOADER.store(get as usize, Ordering::Release);
    let Some(create) = vk_fn::<unsafe extern "system" fn(*const c_void, *const c_void, *mut VkInstance) -> i32>(get, ptr::null(), c"vkCreateInstance") else {
        return R::ERROR_RUNTIME_FAILURE;
    };
    *result = create((*info).vulkan_create_info, (*info).vulkan_allocator, out);
    R::SUCCESS
}

pub unsafe extern "system" fn graphics_device(_: sys::Instance, info: *const sys::VulkanGraphicsDeviceGetInfoKHR, out: *mut VkPhysicalDevice) -> R {
    type Enumerate = unsafe extern "system" fn(VkInstance, *mut u32, *mut VkPhysicalDevice) -> i32;
    let Some(list) = loader().and_then(|g| vk_fn::<Enumerate>(g, (*info).vulkan_instance, c"vkEnumeratePhysicalDevices")) else {
        return R::ERROR_RUNTIME_FAILURE;
    };
    let mut n = 1;
    // One is enough: "incomplete" is positive.
    if list((*info).vulkan_instance, &mut n, out) < 0 || n == 0 {
        return R::ERROR_RUNTIME_FAILURE;
    }
    R::SUCCESS
}

pub unsafe extern "system" fn create_device(_: sys::Instance, info: *const sys::VulkanDeviceCreateInfoKHR, out: *mut sys::platform::VkDevice, result: *mut VkResult) -> R {
    type Create = unsafe extern "system" fn(VkPhysicalDevice, *const c_void, *const c_void, *mut sys::platform::VkDevice) -> i32;
    // The instance is not passed here, so take the symbol from the library.
    let Ok(entry) = symbol(c"vkCreateDevice") else { return R::ERROR_RUNTIME_FAILURE };
    let create: Create = std::mem::transmute(entry);
    *result = create((*info).vulkan_physical_device, (*info).vulkan_create_info, (*info).vulkan_allocator, out);
    R::SUCCESS
}

unsafe fn symbol(name: &std::ffi::CStr) -> Result<*mut c_void, ()> {
    for lib in [c"libvulkan.so", c"libvulkan.so.1"] {
        let h = libc::dlopen(lib.as_ptr(), libc::RTLD_NOW);
        if !h.is_null() {
            let f = libc::dlsym(h, name.as_ptr());
            if !f.is_null() {
                return Ok(f);
            }
        }
    }
    Err(())
}

/// The session's device, with functions of our own to call on it.
pub unsafe fn adopt(b: &sys::GraphicsBindingVulkanKHR) -> Option<Gpu> {
    let get = loader()?;
    let fns = ash::StaticFn { get_instance_proc_addr: std::mem::transmute::<VkGetInstanceProcAddr, vk::PFN_vkGetInstanceProcAddr>(get) };
    let instance = ash::Instance::load(&fns, vk::Instance::from_raw(b.instance as _));
    let device = ash::Device::load(instance.fp_v1_0(), vk::Device::from_raw(b.device as _));
    let queue = device.get_device_queue(b.queue_family_index, b.queue_index);
    Some(Gpu { instance, pdev: vk::PhysicalDevice::from_raw(b.physical_device as _), device, queue, family: b.queue_family_index })
}

fn memory_type(gpu: &Gpu, bits: u32, want: vk::MemoryPropertyFlags) -> Option<u32> {
    // SAFETY: live instance and device.
    let p = unsafe { gpu.instance.get_physical_device_memory_properties(gpu.pdev) };
    (0..p.memory_type_count).find(|&i| bits & (1 << i) != 0 && p.memory_types[i as usize].property_flags.contains(want))
}

pub unsafe extern "system" fn formats(_: sys::Session, cap: u32, count: *mut u32, out: *mut i64) -> R {
    crate::list(&[vk::Format::R8G8B8A8_SRGB.as_raw() as i64, vk::Format::R8G8B8A8_UNORM.as_raw() as i64], cap, count, out)
}

unsafe fn build(gpu: &Gpu, info: &sys::SwapchainCreateInfo) -> Result<(Vec<vk::Image>, Vec<vk::DeviceMemory>), vk::Result> {
    let (mut images, mut memory) = (Vec::new(), Vec::new());
    for _ in 0..IMAGES {
        let image = gpu.device.create_image(
            &vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(vk::Format::from_raw(info.format as i32))
                .extent(vk::Extent3D { width: info.width, height: info.height, depth: 1 })
                .mip_levels(info.mip_count)
                .array_layers(info.array_size)
                .samples(vk::SampleCountFlags::TYPE_1)
                .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::SAMPLED),
            None,
        )?;
        let need = gpu.device.get_image_memory_requirements(image);
        let kind = memory_type(gpu, need.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL).ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
        let mem = gpu.device.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(need.size).memory_type_index(kind), None)?;
        gpu.device.bind_image_memory(image, mem, 0)?;
        images.push(image);
        memory.push(mem);
    }
    Ok((images, memory))
}

pub unsafe extern "system" fn create(_: sys::Session, info: *const sys::SwapchainCreateInfo, out: *mut sys::Swapchain) -> R {
    let info = &*info;
    let mut s = state();
    alive!(s);
    if info.sample_count != 1 || info.face_count != 1 {
        return R::ERROR_FEATURE_UNSUPPORTED;
    }
    let Some(gpu) = s.gpu.as_ref() else { return R::ERROR_HANDLE_INVALID };
    let (images, memory) = match build(gpu, info) {
        Ok(v) => v,
        Err(e) => {
            crate::log(&format!("swapchain: {e}"));
            return R::ERROR_RUNTIME_FAILURE;
        }
    };
    let h = s.handle();
    s.swapchains.insert(h, Swapchain { images, memory, size: [info.width, info.height], next: 0, out: VecDeque::new(), last: None });
    *out = Handle::from_raw(h);
    R::SUCCESS
}

pub fn destroy_swapchain(s: &mut State, h: u64) {
    s.not_ending("xrDestroySwapchain");
    let Some(c) = s.swapchains.remove(&h) else { return };
    let Some(gpu) = s.gpu.as_ref() else { return };
    // SAFETY: the game is done with the images, as the specification asks.
    unsafe {
        for i in c.images {
            gpu.device.destroy_image(i, None);
        }
        for m in c.memory {
            gpu.device.free_memory(m, None);
        }
    }
}

pub unsafe extern "system" fn destroy(chain: sys::Swapchain) -> R {
    destroy_swapchain(&mut state(), chain.into_raw());
    R::SUCCESS
}

pub unsafe extern "system" fn images(chain: sys::Swapchain, cap: u32, count: *mut u32, out: *mut sys::SwapchainImageBaseHeader) -> R {
    let s = state();
    let Some(c) = s.swapchains.get(&chain.into_raw()) else { return R::ERROR_HANDLE_INVALID };
    let all: Vec<_> = c.images.iter().map(|i| sys::SwapchainImageVulkanKHR { ty: sys::SwapchainImageVulkanKHR::TYPE, next: ptr::null_mut(), image: i.as_raw() }).collect();
    crate::list(&all, cap, count, out.cast())
}

pub unsafe extern "system" fn acquire(chain: sys::Swapchain, _: *const sys::SwapchainImageAcquireInfo, out: *mut u32) -> R {
    let mut s = state();
    alive!(s);
    let Some(c) = s.swapchains.get_mut(&chain.into_raw()) else { return R::ERROR_HANDLE_INVALID };
    if c.out.len() as u32 == IMAGES {
        s.wrong("more images acquired than there are");
        return R::ERROR_CALL_ORDER_INVALID;
    }
    *out = c.next;
    c.out.push_back((c.next, false));
    c.next = (c.next + 1) % IMAGES;
    R::SUCCESS
}

pub unsafe extern "system" fn wait(chain: sys::Swapchain, _: *const sys::SwapchainImageWaitInfo) -> R {
    let mut s = state();
    alive!(s);
    let Some(c) = s.swapchains.get_mut(&chain.into_raw()) else { return R::ERROR_HANDLE_INVALID };
    match c.out.iter_mut().find(|i| !i.1) {
        Some(i) => {
            i.1 = true;
            R::SUCCESS
        }
        None => {
            s.wrong("wait for an image not acquired");
            R::ERROR_CALL_ORDER_INVALID
        }
    }
}

pub unsafe extern "system" fn release(chain: sys::Swapchain, _: *const sys::SwapchainImageReleaseInfo) -> R {
    let mut s = state();
    alive!(s);
    let Some(c) = s.swapchains.get_mut(&chain.into_raw()) else { return R::ERROR_HANDLE_INVALID };
    match c.out.front().copied() {
        Some((i, true)) => {
            c.out.pop_front();
            c.last = Some(i);
            R::SUCCESS
        }
        _ => {
            s.wrong("release of an image not waited for");
            R::ERROR_CALL_ORDER_INVALID
        }
    }
}

/// Writes the left eye of the last released image as a PPM file. Runs inside
/// `xrEndFrame`, where the game leaves its queue to the runtime.
pub fn save(s: &State, chain: u64, path: &str) -> Result<(), String> {
    let gpu = s.gpu.as_ref().ok_or("no device")?;
    let c = s.swapchains.get(&chain).ok_or("no swapchain")?;
    let image = c.images[c.last.ok_or("no image")? as usize];
    let [w, h] = c.size;
    let bytes = u64::from(w) * u64::from(h) * 4;
    let d = &gpu.device;
    // SAFETY: live device and image; everything made here is destroyed after
    // the queue is idle. An error leaks them: a test tool may.
    let pixels = unsafe {
        (|| -> Result<Vec<u8>, vk::Result> {
            let buffer = d.create_buffer(&vk::BufferCreateInfo::default().size(bytes).usage(vk::BufferUsageFlags::TRANSFER_DST), None)?;
            let need = d.get_buffer_memory_requirements(buffer);
            let kind = memory_type(gpu, need.memory_type_bits, vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT).ok_or(vk::Result::ERROR_OUT_OF_HOST_MEMORY)?;
            let mem = d.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(need.size).memory_type_index(kind), None)?;
            d.bind_buffer_memory(buffer, mem, 0)?;
            let pool = d.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(gpu.family), None)?;
            let cmd = d.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(1))?[0];
            d.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
            let (drawn, read) = (vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
            let turn = |from, to| {
                let range = vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 };
                let b = vk::ImageMemoryBarrier::default()
                    .image(image)
                    .subresource_range(range)
                    .old_layout(from)
                    .new_layout(to)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                    .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE);
                let all = vk::PipelineStageFlags::ALL_COMMANDS;
                d.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[], &[b]);
            };
            turn(drawn, read);
            let region = vk::BufferImageCopy::default()
                .image_subresource(vk::ImageSubresourceLayers { aspect_mask: vk::ImageAspectFlags::COLOR, mip_level: 0, base_array_layer: 0, layer_count: 1 })
                .image_extent(vk::Extent3D { width: w, height: h, depth: 1 });
            d.cmd_copy_image_to_buffer(cmd, image, read, buffer, &[region]);
            turn(read, drawn);
            d.end_command_buffer(cmd)?;
            d.queue_submit(gpu.queue, &[vk::SubmitInfo::default().command_buffers(&[cmd])], vk::Fence::null())?;
            d.queue_wait_idle(gpu.queue)?;
            let at = d.map_memory(mem, 0, bytes, vk::MemoryMapFlags::empty())?;
            let v = std::slice::from_raw_parts(at.cast::<u8>(), bytes as usize).to_vec();
            d.unmap_memory(mem);
            d.destroy_command_pool(pool, None);
            d.destroy_buffer(buffer, None);
            d.free_memory(mem, None);
            Ok(v)
        })()
    }
    .map_err(|e| e.to_string())?;
    let mut file = format!("P6\n{w} {h}\n255\n").into_bytes();
    file.extend(pixels.as_chunks::<4>().0.iter().flat_map(|p| &p[..3]));
    std::fs::write(path, file).map_err(|e| format!("{path}: {e}"))
}

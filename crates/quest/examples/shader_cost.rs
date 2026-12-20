//! Builds the game's pipelines on the Vulkan driver at hand and leaves.
//! `tools/adreno_cost.sh` runs it on Mesa's driver for Adreno, which prints
//! what each shader costs as it compiles it.

use ash::vk;
use pulsefire::render::Renderer;

fn main() {
    unsafe {
        let entry = ash::Entry::load().expect("libvulkan");
        let app = vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 1, 0));
        let instance = entry.create_instance(&vk::InstanceCreateInfo::default().application_info(&app), None).expect("instance");
        let pdev = instance.enumerate_physical_devices().expect("devices")[0];
        let props = instance.get_physical_device_properties(pdev);
        println!("device: {}", std::ffi::CStr::from_ptr(props.device_name.as_ptr()).to_string_lossy());
        let mut mv = vk::PhysicalDeviceMultiviewFeatures { multiview: vk::TRUE, ..Default::default() };
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(0).queue_priorities(&[1.0])];
        let device = instance.create_device(pdev, &vk::DeviceCreateInfo::default().queue_create_infos(&queues).push_next(&mut mv), None).expect("device");
        let renderer = Renderer::new(&instance, &device, pdev, vk::Format::R8G8B8A8_SRGB, 1, false).expect("renderer");
        drop(renderer);
        device.destroy_device(None);
        instance.destroy_instance(None);
    }
}

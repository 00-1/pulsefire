# Fixed foveated rendering on Quest 3 with Vulkan (research, 2026-12-18, Claude worker 5)

Goal: GPU headroom for the 120 Hz option (GAME_DESIGN §9 asks for "fixed foveation medium"). Desk research only. Nothing here has been tried on a headset.

## Verdict

* On Vulkan, `XR_FB_foveation` alone does nothing visible. The app's own render pass must bind the runtime's **fragment density map (FDM)** image from `XR_FB_foveation_vulkan` through `VK_EXT_fragment_density_map`. The `XR_FB_foveation_vulkan` spec says "The Vulkan graphics API requires an image to be applied to the swapchain". Hotham (Rust), Godot and Rusty-XR all bind it explicitly.
* MSAA with a resolve attachment works with FDM, and so does multiview. Hotham ships 4x MSAA + resolve + multiview + FDM. Shaders and pipelines need no changes.
* Expected gain, per Meta: up to about 25% in pixel-heavy apps, and about 11% at MEDIUM in an ALU-bound example. Simple shaders can *lose* time at LOW. Our scene is simple shading at 4x MSAA, so the gain needs measuring with the new `gpu p50/p99` in the perf line.

## Recipe

1. **OpenXR extensions:** `fb_swapchain_update_state`, `fb_foveation`, `fb_foveation_configuration`, `fb_foveation_vulkan`. All four exist in openxr 0.23's `ExtensionSet`.
2. **Vulkan device** (created through `xrCreateVulkanDeviceKHR`):
   * Add `VK_EXT_fragment_density_map`.
   * Chain `PhysicalDeviceFragmentDensityMapFeaturesEXT { fragment_density_map, fragment_density_map_non_subsampled_images }`. Query support first.
   * The non-subsampled feature is required because the MSAA, depth and swapchain images are not subsampled (VUID-VkFramebufferCreateInfo-renderPass-02553).
   * Whether the Adreno 740 reports it is unconfirmed, though very likely.
3. **Swapchain:**
   * Create it with the raw `create_swapchain`, chaining `SwapchainCreateInfoFoveationFB { flags: FRAGMENT_DENSITY_MAP }`, then call `Swapchain::from_raw`.
   * Enumerate images with the raw `enumerate_swapchain_images`, chaining a `SwapchainImageFoveationVulkanFB` into each `SwapchainImageVulkanKHR`. This gives one FDM image (`image`, `width`, `height`) per colour image, at about 1/32 of the eye resolution.
4. **FDM view:** `TYPE_2D_ARRAY`, `R8G8_UNORM`, 2 layers (view i reads layer i, VUID-02746).
5. **Render pass:** add a 4th attachment:
   * `R8G8_UNORM`, 1 sample.
   * `loadOp` `LOAD` or `DONT_CARE`; `storeOp` `DONT_CARE`.
   * Initial and final layout `FRAGMENT_DENSITY_MAP_OPTIMAL_EXT`.
   * Reference it **only** through `RenderPassFragmentDensityMapCreateInfoEXT` pushed next to `RenderPassMultiviewCreateInfo`. It must not appear in any subpass (VUID-02548).
   * No `SUBSAMPLED` flags anywhere.
   * Keep the MSAA resolve inside the subpass, as we already do. `vkCmdResolveImage` can cost about 3 ms.
6. **Framebuffer:** one per swapchain image, with the FDM view as the 4th attachment and `layers = 1` (multiview).
7. **Profile:**
   * Create it with `session.create_foveation_profile(Some(FoveationLevelProfile { level: MEDIUM, vertical_offset: 0.0, dynamic: DISABLED }))`.
   * Apply it with `update_swapchain` and `SwapchainStateFoveationFB { profile }`.
   * Call that once after creation and again when the level changes, at screen transitions only, because level changes are visible. Use HIGH in menus and MEDIUM in play.
   * The profile may be destroyed after it is applied.
8. **Fallback:** if any extension or feature is missing, keep today's path. The lavapipe screenshot harness has no FDM, so `Renderer::new` needs an optional FDM attachment and must default to off.
9. **Debug on device:** `adb shell setprop debug.oculus.foveation.level 0..3` forces a level, which allows an A/B of the `gpu` numbers without a rebuild.

## Pitfalls

* Text panels are inside the foveated pass. Menu text at the panel edges sits at the periphery only when the player looks away, but check that small HUD text stays readable at MEDIUM.
* Any later pass that does not bind the FDM is not foveated. There are no such passes today.
* The cheaper alternative is to render below the recommended eye-buffer size. 0.9x scale means about 19% fewer pixels, but blurs the whole image. Keep it as the fallback if FDM is unavailable.

## Sources

* OpenXR spec, [`fb_foveation_vulkan.adoc` and `fb_foveation.adoc`](https://github.com/KhronosGroup/OpenXR-Docs/tree/main/specification/sources/chapters/extensions/fb)
* Vulkan spec, [`renderpass.adoc`](https://github.com/KhronosGroup/Vulkan-Docs/blob/main/chapters/renderpass.adoc) (FDM VUIDs)
* Meta, [Fixed foveated rendering (native)](https://developers.meta.com/horizon/documentation/native/android/os-fixed-foveated-rendering/) and [Vulkan for mobile VR rendering](https://developers.meta.com/vr/blog/vulkan-for-mobile-vr-rendering/)
* [Hotham](https://github.com/leetvr/hotham) (`xr_context/mod.rs`, `rendering/swapchain.rs`, `render_context.rs`)
* Godot, [`openxr_vulkan_extension.cpp`](https://github.com/godotengine/godot/blob/master/modules/openxr/extensions/platform/openxr_vulkan_extension.cpp) and `openxr_fb_foveation_extension.cpp`
* openxr 0.23 / openxr-sys 0.15 crate source: `foveation_profile_fb.rs`, plus the generated structs `SwapchainCreateInfoFoveationFB`, `SwapchainImageFoveationVulkanFB` and `SwapchainStateFoveationFB`

# LightCraft Android engineering audit

## Repository baseline

Source commit `fd0b914e6c2bdb274ef05d8904f6f631a4c7d44a` from `Everythingmaven/lightcraft`. Cargo workspace in Rust 2024 edition with Rust 1.95 declared. Code is MIT OR Apache-2.0. Keep the notices and attribution for bundled assets and dependencies with a distributed package. The launcher uses the app’s existing icon under `assets/app-icon`.

LightcraftApp implements Library and Develop, including the editing panels and preview. The desktop eframe wrapper forwards raw input and adds GPU texture integration, window controls, preferences and host services.

The catalog, develop, pipeline, RAW, codecs, preview and GPU crates implement non-destructive editing and rendering. CPU rendering is the reference for the GPU compute implementation.

The existing desktop executable enters through `apps/lightcraft/src/main.rs`. The Android entry point is `apps/lightcraft-android/src/lib.rs`. The original desktop manifest and entry point are left intact. The pinned egui/eframe and winit forks include NativeActivity support and wgpu surface lifecycle handling. Android uses a single activity with egui viewports embedded. The initial package targets ARM64 and declares minimum API 28 and target API 36. Those SDK values are initial engineering choices pending device testing.

## Project compatibility and data safety

The native catalog stores original paths, edits, metadata and albums using a journal and periodic snapshots. Lightroom imports use the read-only SQLite reader, while XMP sidecars use the existing interop code. Keep the active library on local storage with its locking and recovery semantics. This change leaves the format schema intact. Verify provider copies and interrupted saves against temporary copies of desktop projects before handling originals.

The Android host adds an app-private Photos location to the existing Local panel. Commands using the asynchronous picker can select photos, presets, or an output destination in that directory. Export services use the engine's existing atomic file writer.

On a device, import a fixture from Photos, adjust exposure, relaunch and verify the edit in the library, then export and verify the saved image. Check cancellation and whether export correctly prompts before replacing a destination.

## Build and installation

Use the shared `packaging/android/build-android.sh` in the Everythingmaven SoundCraft fork with the Rust ARM64 Android target, NDK r28c, Android platform 36 and build-tools 36. The installer is applicable when a signed APK has passed the script. Install with `adb -s SERIAL install -r lightcraft-arm64.apk` and launch LightCraft from the launcher. This host has a separate application ID of `com.everythingmaven.lightcraft`.

Catalog tests cover torn appends and journals. RAW tests cover DNG and camera formats, and the engine tests include editing flows. A device test must exercise importing an original, adjusting it, restarting, and exporting it.

## Limitations and remaining work

The first host opens the original journaled catalog in app-private storage. Add a persistent preferences path, document-provider selection and original relinking, and integrate Android renderer capabilities. Measure RAW decoding, memory consumption and export on a device with large inputs.

The debug APK was built without the optional Craft font bundle. The build warns that Chinese and Japanese text can render as boxes. Rebuild with the pinned Craft fonts checkout and include those fonts’ licenses for distribution.

Landscape affords the most workspace room. Android follows the system orientation setting. Below the desktop minimum width, a horizontal scrollbar pans the existing workspace without taking drags from editing tools. On a device, rotate with a document open, check that menus and panels remain reachable, and verify that rotating back preserves the workspace. Touch sizing, gestures, external input and DeX still require verification or implementation. The app’s existing layout is the source of the Android workspace. Phone-sized menu and panel reachability require device tests. Startup, GPU, memory, battery and thermal measurements remain pending.

## Android Files access

Open and Import dialogs offer **Browse Android Files…**. The shared Android callback copies a selected document into the app's private workspace before the existing Rust loader reads it. The copy keeps the original name and uses a unique directory. For projects with relative media links, use **Import Android folder…**, select the folder that contains the project and its media, then open the project from the resulting list. The provider folder is copied as a tree. Links pointing outside that tree or using absolute desktop paths may need relinking. Save and export write to app-private destinations. **Copy a workspace file to Android Files** in the file dialogs publishes a completed file from the workspace root through the system picker.

Use **Export to Android Files…** to prepare a rendered photo or batch, then confirm Export. Android Files asks for the parent folder after the batch finishes. Use **Save to Android Files…** in supported single-file export dialogs. Completed files are kept under the private workspace’s Android Exports folder and can be sent again from the copy control. Provider writes and cancellation require device verification.

LightCraft’s catalog stays in private app storage. Its photo batches can be published to a user-selected Android Files folder after the exporter finishes. Provider behavior still requires a device test.

## Verification evidence

- Baseline Cargo dependency resolution passed on the recorded commit.
- The baseline Android host linked for ARM64. The current browser integration passed `cargo check --locked --target aarch64-linux-android`.
- Baseline APK build and signing status is **signed and verified (85.6 MiB)**.
- Manifest and launcher resource check status is **passed**.
- Existing Linux library test status is **344 passed, 0 failed, 3 ignored**.
- Workspace formatting passed `cargo fmt --all --check`.
- Existing architecture check status is **passed**.
- Linux desktop compilation status is **pending**.
- Android device testing remains pending.
- Seven host filesystem tests passed for the Android Photos browser.
- Logs in the workspace root under `lightcraft.android-*.log`, `lightcraft.apk-build.log`, `lightcraft.format-test.log` and `packaging-test.log`. The Android dependency license inventory is in `lightcraft.android-licenses.log`.

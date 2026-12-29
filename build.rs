//! Embeds `assets/icon/app.ico` as the Windows executable icon resource when
//! building for Windows (both MSVC x64/ARM64 and mingw-w64 GNU targets).

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_precompiled_dxbc)");
    println!("cargo:rerun-if-changed=assets/icon/app.ico");
    println!("cargo:rerun-if-changed=src/figure.wgsl");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico_path = manifest_dir.join("assets").join("icon").join("app.ico");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    #[cfg(windows)]
    if env::var("CARGO_FEATURE_DESKTOP").is_ok() {
        match precompile_dxbc(&manifest_dir.join("src").join("figure.wgsl"), &out_dir) {
            Ok(()) => println!("cargo:rustc-cfg=has_precompiled_dxbc"),
            Err(err) => println!("cargo:warning=DXBC precompilation skipped (falling back to runtime FXC): {err}"),
        }
    }

    if target_env == "msvc" {
        let res_path = out_dir.join("pawcursor.res");
        let ico = fs::read(&ico_path).expect("assets/icon/app.ico must exist");
        let res = build_win32_res(&ico).expect("valid assets/icon/app.ico");
        fs::write(&res_path, res).expect("write pawcursor.res");
        println!("cargo:rustc-link-arg-bin=cat-cursor={}", res_path.display());
    } else if target_env == "gnu" {
        let rc_path = out_dir.join("pawcursor.rc");
        let obj_path = out_dir.join("pawcursor-res.o");
        let escaped = ico_path.to_string_lossy().replace('\\', "/");
        fs::write(&rc_path, format!("1 ICON \"{escaped}\"\n")).expect("write pawcursor.rc");

        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".into());
        let candidates = [
            format!("{arch}-w64-mingw32-windres"),
            "x86_64-w64-mingw32-windres".into(),
            "windres".into(),
        ];
        let mut built = false;
        for tool in candidates {
            if let Ok(status) = Command::new(&tool)
                .args([rc_path.to_str().unwrap(), "-O", "coff", "-o", obj_path.to_str().unwrap()])
                .status()
                && status.success()
            {
                built = true;
                break;
            }
        }
        if built && Path::new(&obj_path).exists() {
            println!("cargo:rustc-link-arg-bin=cat-cursor={}", obj_path.display());
        } else {
            println!("cargo:warning=windres not found; Windows GNU binary built without embedded icon");
        }
    }
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_resource(out: &mut Vec<u8>, type_id: u16, name_id: u16, data: &[u8]) {
    // Win32 RESOURCEHEADER (32 bytes when TYPE and NAME are numeric ordinals)
    push_u32(out, data.len() as u32); // DataSize
    push_u32(out, 32); // HeaderSize
    push_u16(out, 0xFFFF); // TYPE ordinal marker
    push_u16(out, type_id);
    push_u16(out, 0xFFFF); // NAME ordinal marker
    push_u16(out, name_id);
    push_u32(out, 0); // DataVersion
    push_u16(out, 0x1030); // MemoryFlags: MOVEABLE | PURE | DISCARDABLE
    push_u16(out, 0x0409); // LanguageId: en-US
    push_u32(out, 0); // Version
    push_u32(out, 0); // Characteristics
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// Converts a standard `.ico` file directly into a Win32 `.res` binary file
/// containing `RT_ICON` (type 3) entries and an `RT_GROUP_ICON` (type 14) header.
fn build_win32_res(ico: &[u8]) -> Result<Vec<u8>, String> {
    if ico.len() < 6 {
        return Err("ICO too short".into());
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || ico_type != 1 || count == 0 {
        return Err("invalid ICO header".into());
    }
    if ico.len() < 6 + count * 16 {
        return Err("ICO directory truncated".into());
    }

    let mut res = Vec::with_capacity(ico.len() + 256);
    // Required 32-byte null resource header for 32-bit .RES files
    push_u32(&mut res, 0); // DataSize
    push_u32(&mut res, 32); // HeaderSize
    push_u16(&mut res, 0xFFFF);
    push_u16(&mut res, 0);
    push_u16(&mut res, 0xFFFF);
    push_u16(&mut res, 0);
    push_u32(&mut res, 0);
    push_u16(&mut res, 0);
    push_u16(&mut res, 0);
    push_u32(&mut res, 0);
    push_u32(&mut res, 0);

    // GRPICONDIR payload for RT_GROUP_ICON
    let mut group = Vec::with_capacity(6 + count * 14);
    push_u16(&mut group, 0); // idReserved
    push_u16(&mut group, 1); // idType = ICO
    push_u16(&mut group, count as u16);

    for i in 0..count {
        let off = 6 + i * 16;
        let entry = &ico[off..off + 16];
        let img_size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let img_offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        if img_offset + img_size > ico.len() {
            return Err(format!("ICO entry {i} out of bounds"));
        }
        let icon_id = (i + 1) as u16;
        write_resource(&mut res, 3 /* RT_ICON */, icon_id, &ico[img_offset..img_offset + img_size]);

        // GRPICONDIRENTRY = first 12 bytes of ICONDIRENTRY + u16 nID
        group.extend_from_slice(&entry[0..12]);
        push_u16(&mut group, icon_id);
    }

    write_resource(&mut res, 14 /* RT_GROUP_ICON */, 1, &group);
    Ok(res)
}

#[cfg(windows)]
fn precompile_dxbc(wgsl_path: &Path, out_dir: &Path) -> Result<(), String> {
    use naga::{
        ResourceBinding, ShaderStage,
        back::hlsl,
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    use std::ffi::CString;

    let wgsl_src = fs::read_to_string(wgsl_path).map_err(|e| format!("read {}: {e}", wgsl_path.display()))?;
    let module = wgsl::parse_str(&wgsl_src).map_err(|e| format!("WGSL parse failed: {}", e.emit_to_string(&wgsl_src)))?;
    let info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .map_err(|e| format!("WGSL validate failed: {e}"))?;

    let mut binding_map = hlsl::BindingMap::default();
    binding_map.insert(
        ResourceBinding { group: 0, binding: 0 },
        hlsl::BindTarget { space: 0, register: 0, ..Default::default() },
    );
    let options = hlsl::Options {
        shader_model: hlsl::ShaderModel::V5_1,
        binding_map,
        fake_missing_bindings: false,
        zero_initialize_workgroup_memory: false,
        restrict_indexing: false,
        force_loop_bounding: false,
        ..Default::default()
    };

    let frag_ep = hlsl::FragmentEntryPoint::new(&module, "fs").ok_or("missing fs entry point")?;
    let compile_stage = |stage: ShaderStage, ep_name: &str, target: &str, with_frag: bool| -> Result<Vec<u8>, String> {
        let pipeline_options = hlsl::PipelineOptions {
            entry_point: Some((stage, ep_name.to_string())),
            multisampled: false,
        };
        let mut hlsl_src = String::new();
        let mut writer = hlsl::Writer::new(&mut hlsl_src, &options, &pipeline_options);
        let reflection = writer
            .write(&module, &info, with_frag.then_some(&frag_ep))
            .map_err(|e| format!("HLSL write ({ep_name}): {e}"))?;
        let hlsl_ep = reflection
            .entry_point_names
            .into_iter()
            .next()
            .ok_or_else(|| format!("missing reflected entry point for {ep_name}"))?
            .map_err(|e| format!("reflected entry point error ({ep_name}): {e}"))?;
        let c_ep = CString::new(hlsl_ep).map_err(|e| e.to_string())?;
        let c_target = CString::new(target).map_err(|e| e.to_string())?;
        fxc_compile(&hlsl_src, &c_ep, &c_target)
    };

    let vs_dxbc = compile_stage(ShaderStage::Vertex, "vs", "vs_5_1", true)?;
    let fs_dxbc = compile_stage(ShaderStage::Fragment, "fs", "ps_5_1", false)?;
    fs::write(out_dir.join("figure_vs.dxbc"), vs_dxbc).map_err(|e| e.to_string())?;
    fs::write(out_dir.join("figure_fs.dxbc"), fs_dxbc).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(windows)]
fn fxc_compile(source: &str, entry_point: &std::ffi::CStr, target: &std::ffi::CStr) -> Result<Vec<u8>, String> {
    use std::ffi::{c_char, c_void};
    use std::ptr::{null, null_mut};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const c_char) -> *const c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }

    type D3DCompileFn = unsafe extern "system" fn(
        src_data: *const c_void,
        src_data_size: usize,
        source_name: *const c_char,
        defines: *const c_void,
        include: *const c_void,
        entrypoint: *const c_char,
        target: *const c_char,
        flags1: u32,
        flags2: u32,
        code: *mut *mut c_void,
        error_msgs: *mut *mut c_void,
    ) -> i32;

    #[repr(C)]
    struct ID3DBlobVtbl {
        _query_interface: *const c_void,
        _add_ref: *const c_void,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_buffer_pointer: unsafe extern "system" fn(*mut c_void) -> *const c_void,
        get_buffer_size: unsafe extern "system" fn(*mut c_void) -> usize,
    }

    unsafe fn blob_bytes(blob: *mut c_void) -> Vec<u8> {
        let vtbl = unsafe { &**(blob.cast::<*const ID3DBlobVtbl>()) };
        let ptr = unsafe { (vtbl.get_buffer_pointer)(blob) }.cast::<u8>();
        let len = unsafe { (vtbl.get_buffer_size)(blob) };
        let out = if ptr.is_null() || len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
        };
        unsafe { (vtbl.release)(blob) };
        out
    }

    const D3DCOMPILE_ENABLE_STRICTNESS: u32 = 1 << 11;
    const D3DCOMPILE_OPTIMIZATION_LEVEL3: u32 = 1 << 15;

    // SAFETY: Standard Win32 dynamic load of system d3dcompiler_47.dll and COM blob cleanup.
    unsafe {
        let lib = LoadLibraryA(c"d3dcompiler_47.dll".as_ptr());
        if lib.is_null() {
            return Err("d3dcompiler_47.dll not found".into());
        }
        let proc = GetProcAddress(lib, c"D3DCompile".as_ptr());
        if proc.is_null() {
            FreeLibrary(lib);
            return Err("D3DCompile symbol not found in d3dcompiler_47.dll".into());
        }
        let compile: D3DCompileFn = std::mem::transmute(proc);
        let mut code: *mut c_void = null_mut();
        let mut errors: *mut c_void = null_mut();
        let hr = compile(
            source.as_ptr().cast(),
            source.len(),
            c"figure.wgsl".as_ptr(),
            null(),
            null(),
            entry_point.as_ptr(),
            target.as_ptr(),
            D3DCOMPILE_ENABLE_STRICTNESS | D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            &mut errors,
        );
        let err_text = if !errors.is_null() {
            String::from_utf8_lossy(&blob_bytes(errors)).into_owned()
        } else {
            String::new()
        };
        let result = if hr >= 0 && !code.is_null() {
            Ok(blob_bytes(code))
        } else {
            if !code.is_null() {
                let _ = blob_bytes(code);
            }
            Err(format!("D3DCompile failed (HRESULT=0x{:08x}): {err_text}", hr as u32))
        };
        FreeLibrary(lib);
        result
    }
}

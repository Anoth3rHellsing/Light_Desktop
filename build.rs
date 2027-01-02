//! Incrusta en el .exe el icono, la versión y el manifiesto (DPI por monitor, Windows 10/11).

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity type="win32" name="LightDesktop" version="1.0.0.0" processorArchitecture="*"/>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </asmv3:windowsSettings>
  </asmv3:application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Las bibliotecas de Windows, siempre de la carpeta de Windows y no de la del programa, que
    // puede ser la de descargas.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    println!("cargo:rerun-if-changed=src/litedesk.cpp");
    cc::Build::new()
        .cpp(true)
        .file("src/litedesk.cpp")
        .define("UNICODE", None)
        .define("_UNICODE", None)
        .flag_if_supported("/utf-8")
        .flag_if_supported("/EHsc")
        .std("c++17")
        .compile("litedesk");
    println!("cargo:rustc-link-lib=gdiplus");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set_manifest(MANIFEST)
        .set("ProductName", "LightDesktop")
        .set("FileDescription", "LightDesktop")
        .set("InternalName", "LightDesktop")
        .set("OriginalFilename", "LightDesktop.exe")
        .set("LegalCopyright", "MIT License");
    // Sin recursos el programa funciona igual: mejor un aviso que una compilación rota.
    if let Err(err) = res.compile() {
        println!("cargo:warning=no se pudieron incrustar los recursos de Windows: {err}");
    }
}

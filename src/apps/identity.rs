//! De qué aplicación es cada ventana.
//!
//! El programa solo no lo dice: las de la Tienda comparten anfitrión, las webs instaladas son el
//! navegador, y `mmc`, `java` o `python` son lo que estén ejecutando. Windows lo resuelve con un
//! identificador (el AppUserModelID) que declara la ventana o trae el paquete. Aquí se junta lo que
//! se sabe de la ventana con el catálogo; preguntárselo a Windows es cosa de `platform`.

use super::{AppEntry, Catalog, Launch};
use crate::startup::split_command;
use crate::system::usage::pretty_exe;

/// Lo que Windows sabe de una ventana, aparte de su programa.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// El identificador que declara la propia ventana.
    pub window: String,
    /// El del paquete con el que se instaló su programa.
    pub package: String,
    /// Lo que ejecuta, si su programa es un intérprete.
    pub script: String,
    /// El identificador que saca Windows de la ruta, para quien no declara ninguno.
    pub path_id: String,
    /// Cómo se llama y cómo se vuelve a abrir, si lo dice.
    pub name: String,
    pub command: String,
    /// Claves de icono: el que declara y el que lleva puesto la ventana.
    pub icon: String,
    pub own_icon: String,
    /// Windows ya la tiene entre sus aplicaciones, aunque el catálogo aún no: se acaba de instalar.
    pub installed: bool,
    /// Su marco lo pone el anfitrión de las de la Tienda.
    pub hosted: bool,
}

/// Con qué se abre otra ventana de una aplicación que no está en el catálogo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    App(Launch),
    Command(String),
}

/// La aplicación de una ventana, ya decidida. Vacía si no hay forma de saberlo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppRef {
    /// Las que comparten clave van juntas.
    pub key: String,
    /// En el catálogo.
    pub id: Option<String>,
    /// Vacío: no se sabe más que el programa.
    pub name: String,
    pub icon: String,
    pub open: Option<Opening>,
    /// El identificador declarado, si no es el de ninguna del catálogo: también puede tener lista de salto.
    pub declared: String,
    /// El nombre con el que se apunta su uso, cuando el del programa sería el de otra cosa.
    pub counted: Option<String>,
    /// Solo se sabe por el programa.
    pub by_exe: bool,
}

impl AppRef {
    pub fn label(&self, exe: &str) -> String {
        if self.name.is_empty() { pretty_exe(exe) } else { self.name.clone() }
    }

    pub fn icon<'a>(&'a self, exe: &'a str) -> &'a str {
        if self.icon.is_empty() { exe } else { &self.icon }
    }

    /// ¿Es esta aplicación del catálogo? Varias pueden abrir el mismo programa: entonces vale cualquiera.
    pub fn is(&self, id: &str, target: &str, exe: &str) -> bool {
        self.id.as_deref() == Some(id) || (self.by_exe || self.key.is_empty()) && !target.is_empty() && target.eq_ignore_ascii_case(exe)
    }
}

/// El programa anfitrión que comparten las de la Tienda: no dice cuál es cada una.
pub fn is_host(exe: &str) -> bool {
    file_name(exe).eq_ignore_ascii_case("ApplicationFrameHost.exe")
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// El identificador que declara una entrada del catálogo. Los que son una ruta los pone Windows a
/// quien no declara ninguno: no dicen que otro identificador sea de otra aplicación.
fn declared_by(app: &AppEntry) -> Option<&str> {
    match &app.launch {
        Launch::AppsFolder(id) if !id.contains('\\') => Some(id),
        _ => None,
    }
}

/// Otro perfil del navegador ("Chrome.UserData.Profile1") sigue siendo el navegador.
fn is_profile(extra: &str) -> bool {
    extra.get(..9).is_some_and(|dir| dir.eq_ignore_ascii_case("UserData.")) && !extra.contains('_')
}

/// El sitio de una web abierta como aplicación sin instalar: "chat.ejemplo.es_sala" → "chat.ejemplo.es".
fn site_of(extra: &str) -> Option<&str> {
    extra.split_once('_').map(|(site, _)| site).filter(|site| !site.is_empty())
}

pub fn resolve(catalog: &Catalog, who: &Identity, exe: &str) -> AppRef {
    let by_exe = || if is_host(exe) { None } else { catalog.with_id(&who.path_id).filter(|_| who.script.is_empty()).or_else(|| catalog.by_exe(exe)) };
    let name_if = |other: bool, name: &str| (other && !name.is_empty()).then(|| name.replace(['\\', '/'], "-"));
    let known = |app: &AppEntry| AppRef {
        key: app.id.clone(),
        id: Some(app.id.clone()),
        name: app.name.clone(),
        icon: app.icon_key.clone(),
        // Una web instalada cuenta por su nombre: por el programa sería el navegador.
        counted: name_if(who.hosted || !who.script.is_empty() || by_exe().is_some_and(|other| other.id != app.id), &app.name),
        ..Default::default()
    };
    let first = |options: [&str; 3]| options.into_iter().find(|text| !text.is_empty()).unwrap_or_default().to_string();

    // Lo que declara la ventana manda, también si no es de nadie conocido.
    if !who.window.is_empty() {
        if let Some(app) = catalog.with_id(&who.window) {
            return known(app);
        }
        let key = format!("id:{}", who.window.to_lowercase());
        let declared = who.window.clone();
        let owner = by_exe();
        // Lo que añade al identificador de su programa: así lo hacen los navegadores.
        let extra = owner.and_then(declared_by).and_then(|own| declared.get(own.len()..)?.strip_prefix('.').filter(|_| declared[..own.len()].eq_ignore_ascii_case(own))).unwrap_or_default();
        if let Some(app) = owner.filter(|_| is_profile(extra)) {
            return known(app);
        }
        let name = if who.name.is_empty() { site_of(extra).unwrap_or_default().to_string() } else { who.name.clone() };
        // Su programa es de una aplicación con otro identificador (la web de un navegador), o dice
        // cómo se abre ella: no es la del programa.
        let other = !who.command.is_empty() || owner.is_some_and(|app| declared_by(app).is_some());
        return match owner.filter(|_| !other) {
            Some(app) => AppRef { key, declared, ..known(app) },
            None => AppRef {
                key,
                declared,
                icon: first([&who.icon, &who.own_icon, exe]),
                open: match who.command.as_str() {
                    "" if who.installed => Some(Opening::App(Launch::AppsFolder(who.window.clone()))),
                    "" if other || who.hosted || exe.is_empty() => None,
                    "" => Some(Opening::App(Launch::Path(exe.to_string()))),
                    command => Some(Opening::Command(command.to_string())),
                },
                counted: name_if(other || who.hosted, &name),
                name,
                ..Default::default()
            },
        };
    }
    // Un intérprete también puede venir en un paquete (Python, el de la Tienda).
    if !who.script.is_empty() {
        if let Some(app) = catalog.with_id(&who.path_id).or_else(|| catalog.by_exe(&who.script)) {
            return known(app);
        }
        let name = script_name(&who.script);
        let console = who.script.to_ascii_lowercase().ends_with(".msc");
        return AppRef {
            key: format!("script:{}:{}", file_name(exe).to_lowercase(), who.script.to_lowercase()),
            icon: if console { who.script.clone() } else { first([&who.own_icon, exe, ""]) },
            open: console.then(|| Opening::App(Launch::Path(who.script.clone()))),
            counted: name_if(true, &name),
            name,
            ..Default::default()
        };
    }
    if !who.package.is_empty() {
        if let Some(app) = catalog.with_id(&who.package) {
            return known(app);
        }
        if let Some(app) = by_exe() {
            return AppRef { by_exe: true, ..known(app) };
        }
        return AppRef {
            key: format!("id:{}", who.package.to_lowercase()),
            declared: who.package.clone(),
            name: who.name.clone(),
            icon: format!("shell:AppsFolder\\{}", who.package),
            open: Some(Opening::App(Launch::AppsFolder(who.package.clone()))),
            counted: name_if(who.hosted, &who.name),
            ..Default::default()
        };
    }
    if exe.is_empty() || is_host(exe) {
        return AppRef::default();
    }
    match by_exe() {
        Some(app) => AppRef { by_exe: true, ..known(app) },
        None => AppRef {
            key: format!("exe:{}", exe.to_lowercase()),
            icon: exe.to_string(),
            open: Some(Opening::App(Launch::Path(exe.to_string()))),
            by_exe: true,
            ..Default::default()
        },
    }
}

// ---------------------------------------------------------------------------
// Qué ejecuta un intérprete
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Interpreter {
    Mmc,
    PowerShell,
    Java,
    Python,
    ScriptHost,
}

fn interpreter(exe: &str) -> Option<Interpreter> {
    let name = file_name(exe).to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    Some(match name {
        "mmc" => Interpreter::Mmc,
        "powershell" | "pwsh" => Interpreter::PowerShell,
        "java" | "javaw" => Interpreter::Java,
        "wscript" | "cscript" | "mshta" => Interpreter::ScriptHost,
        // python, pythonw, python3, python3.12…
        _ if name.strip_prefix("python").is_some_and(|rest| rest.trim_start_matches('w').chars().all(|c| c.is_ascii_digit() || c == '.')) => Interpreter::Python,
        _ => return None,
    })
}

/// ¿Hay que mirar su orden para saber qué es?
pub fn runs_scripts(exe: &str) -> bool {
    interpreter(exe).is_some()
}

/// Los argumentos de una orden, sin comillas.
fn arguments(command: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in split_command(command).1.chars() {
        match c {
            '"' => (quoted, any) = (!quoted, true),
            c if c.is_whitespace() && !quoted => {
                if std::mem::take(&mut any) {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(word);
    }
    out
}

/// Lo que ejecuta un intérprete según su orden: la consola de `mmc`, el `.ps1`, el `.jar` o la
/// clase, el `.py` o el módulo. `None` si no es uno, o si se ha abierto a secas.
pub fn script_of(exe: &str, command: &str) -> Option<String> {
    let kind = interpreter(exe)?;
    let args = arguments(command);
    let mut args = args.iter().map(String::as_str);
    let found = loop {
        let arg = args.next()?;
        let lower = arg.to_ascii_lowercase();
        let option = lower.strip_prefix(['-', '/']);
        match (kind, option) {
            (Interpreter::PowerShell, Some("f" | "fi" | "fil" | "file")) => break args.next()?,
            (Interpreter::PowerShell, Some(option)) => {
                // Se pueden abreviar: basta con que empiecen igual.
                let is = |names: &[&str]| names.iter().any(|name| name.starts_with(option));
                if is(&["command", "encodedcommand"]) || option == "ec" || option == "cwa" {
                    return None;
                }
                if is(&["executionpolicy", "windowstyle", "version", "inputformat", "outputformat", "configurationname", "psconsolefile", "workingdirectory", "settingsfile", "custompipename"])
                    || matches!(option, "ep" | "wd")
                {
                    args.next();
                }
            }
            (Interpreter::Java, Some("jar" | "m" | "-module")) => break args.next()?,
            (Interpreter::Java, Some("cp" | "classpath" | "-class-path" | "p" | "-module-path" | "-upgrade-module-path" | "-add-modules" | "-add-opens" | "-add-exports" | "-add-reads")) => drop(args.next()),
            (Interpreter::Python, Some("m")) => break args.next()?,
            (Interpreter::Python, Some("c")) => return None,
            // -W y -X llevan su valor detrás; -x, no.
            (Interpreter::Python, Some(_)) if arg == "-W" || arg == "-X" => drop(args.next()),
            (_, Some(_)) => {}
            // PowerShell toma lo suelto por una orden, que puede ser un archivo o no.
            (Interpreter::PowerShell, None) if !lower.ends_with(".ps1") => return None,
            (Interpreter::Java, None) if arg.starts_with('@') => {}
            _ => break arg,
        }
    };
    (!found.is_empty()).then(|| found.to_string())
}

/// "C:\Cosas\servicios.msc" → "Servicios"; "com.ejemplo.Editor" → "Editor".
fn script_name(script: &str) -> String {
    let file = file_name(script);
    let name = match file.rsplit_once('.') {
        Some((stem, "msc" | "MSC" | "ps1" | "jar" | "py" | "pyw" | "pyz" | "vbs" | "js" | "wsf" | "hta")) => stem,
        // Una clase o un módulo: lo de delante es dónde está.
        Some((_, last)) if file == script => last,
        _ => file,
    };
    pretty_exe(name)
}

#[cfg(test)]
mod tests {
    use super::super::{build_catalog, RawApp, Source};
    use super::*;

    const CHROME: &str = "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
    const HOST: &str = "C:\\Windows\\System32\\ApplicationFrameHost.exe";
    const MMC: &str = "C:\\Windows\\System32\\mmc.exe";

    fn catalog() -> Catalog {
        let raw = |name: &str, launch: Launch, target: &str, source: Source| RawApp {
            name: name.into(),
            launch,
            target: target.into(),
            folder: String::new(),
            source,
            icon_key: format!("icono de {name}"),
            native_id: "42".into(),
        };
        let folder = |name: &str, id: &str, target: &str| raw(name, Launch::AppsFolder(id.into()), target, Source::Store);
        let link = |name: &str, target: &str| raw(name, Launch::Path(format!("C:\\{name}.lnk")), target, Source::StartMenu);
        let mut catalog = Catalog::default();
        catalog.replace(build_catalog(vec![
            folder("Calculadora", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", ""),
            folder("Explorador de archivos", "Microsoft.Windows.Explorer", ""),
            folder("Google Chrome", "Chrome", CHROME),
            folder("Correo", "Chrome._crx_abc", "C:\\Program Files\\Google\\Chrome\\Application\\chrome_proxy.exe"),
            link("Node.js command prompt", "C:\\Windows\\System32\\cmd.exe"),
            link("Consola", "C:\\Windows\\System32\\cmd.exe"),
            link("Servicios", "C:\\Windows\\System32\\services.msc"),
            link("Editor", "C:\\Editor\\editor.exe"),
            raw("Hades", Launch::Url("steam://42".into()), "D:\\Juegos\\Hades", Source::Steam),
        ]));
        catalog
    }

    fn window(id: &str) -> Identity {
        Identity { window: id.into(), ..Default::default() }
    }

    fn name(who: &Identity, exe: &str) -> String {
        resolve(&catalog(), who, exe).name
    }

    #[test]
    fn a_window_finds_its_app() {
        let packaged = |id: &str| Identity { package: id.into(), hosted: true, ..Default::default() };
        assert_eq!(name(&packaged("microsoft.windowscalculator_8wekyb3d8bbwe!app"), HOST), "Calculadora");
        assert_eq!(resolve(&catalog(), &Identity::default(), HOST), AppRef::default());
        // El identificador manda sobre el programa; si no es de nadie, vale el programa.
        assert_eq!(name(&window("Microsoft.Windows.Explorer"), "C:\\windows\\system32\\CMD.EXE"), "Explorador de archivos");
        assert_eq!(name(&window("x"), "C:\\windows\\system32\\CMD.EXE"), "Consola");
        assert_eq!(name(&Identity::default(), "C:\\Windows\\explorer.exe"), "Explorador de archivos");
        assert_eq!(name(&Identity::default(), "D:\\Juegos\\Hades\\x64\\Hades.exe"), "Hades");
        assert_eq!(name(&Identity::default(), "D:\\Juegos\\Hades II\\Hades2.exe"), "");
        assert_eq!(name(&Identity::default(), ""), "");
    }

    #[test]
    fn a_store_app_is_not_its_host() {
        let who = Identity { package: "Otra_1!App".into(), name: "Otra".into(), hosted: true, ..Default::default() };
        let app = resolve(&catalog(), &who, HOST);
        assert_eq!((app.name.as_str(), app.icon.as_str(), app.id.as_deref()), ("Otra", "shell:AppsFolder\\Otra_1!App", None));
        assert_eq!(app.open, Some(Opening::App(Launch::AppsFolder("Otra_1!App".into()))));
        assert_eq!(app.counted.as_deref(), Some("Otra"));
    }

    #[test]
    fn a_web_app_is_not_its_browser() {
        let catalog = catalog();
        let browser = resolve(&catalog, &window("Chrome"), CHROME);
        assert_eq!((browser.name.as_str(), browser.counted.as_deref()), ("Google Chrome", None));
        // Sin identificador, junto a las demás del navegador.
        assert_eq!(resolve(&catalog, &Identity::default(), CHROME).key, browser.key);

        let installed = resolve(&catalog, &window("Chrome._crx_abc"), CHROME);
        assert_eq!((installed.name.as_str(), installed.counted.as_deref()), ("Correo", Some("Correo")));
        assert_ne!(installed.key, browser.key);

        // Sin instalar ni decir nada más: ni nombre ni forma de abrir otra, pero tampoco los del navegador.
        let loose = resolve(&catalog, &Identity { own_icon: "suyo".into(), ..window("Chrome.ejemplo.es") }, CHROME);
        assert_eq!((loose.id.as_deref(), loose.name.as_str(), loose.icon.as_str(), &loose.open), (None, "", "suyo", &None));

        // El sitio sí se sabe por el identificador.
        let site = resolve(&catalog, &window("Chrome.chat.ejemplo.es_sala.UserData.Profile1"), CHROME);
        assert_eq!((site.name.as_str(), site.counted.as_deref()), ("chat.ejemplo.es", Some("chat.ejemplo.es")));
        assert_eq!(resolve(&catalog, &window("Chrome._crx_otra"), CHROME).name, "");
        // Recién instalada: Windows ya la conoce.
        let new = resolve(&catalog, &Identity { name: "Otra".into(), installed: true, ..window("Chrome._crx_otra") }, CHROME);
        assert_eq!((new.name.as_str(), new.open), ("Otra", Some(Opening::App(Launch::AppsFolder("Chrome._crx_otra".into())))));
        // Otro perfil es el mismo navegador.
        assert_eq!(resolve(&catalog, &window("Chrome.UserData.Profile1"), CHROME), browser);

        let told = Identity { name: "Notas".into(), command: "chrome.exe --app-id=xyz".into(), icon: "res:notas.ico,0".into(), ..window("Chrome._crx_xyz") };
        let told = resolve(&catalog, &told, CHROME);
        assert_eq!((told.name.as_str(), told.icon.as_str()), ("Notas", "res:notas.ico,0"));
        assert_eq!(told.open, Some(Opening::Command("chrome.exe --app-id=xyz".into())));
        assert_eq!(told.counted.as_deref(), Some("Notas"));
    }

    #[test]
    fn two_apps_in_one_program_stay_apart() {
        let catalog = catalog();
        let (one, two) = (resolve(&catalog, &window("Editor.Uno"), "C:\\Editor\\editor.exe"), resolve(&catalog, &window("Editor.Dos"), "C:\\Editor\\editor.exe"));
        assert_ne!(one.key, two.key);
        // Su acceso no declara identificador: siguen siendo del Editor, y se puede fijar.
        assert_eq!((one.id.as_deref(), one.name.as_str()), (Some("app:editor"), "Editor"));
        // Lo guardado del uso va por el programa.
        assert_eq!(one.counted, None);
    }

    #[test]
    fn an_interpreter_is_what_it_runs() {
        let catalog = catalog();
        let runs = |script: &str| Identity { script: script.into(), ..Default::default() };
        assert_eq!(resolve(&catalog, &runs("c:\\windows\\system32\\SERVICES.msc"), MMC).id.as_deref(), Some("app:servicios"));
        let own = resolve(&catalog, &runs("D:\\Mías\\redes.msc"), MMC);
        assert_eq!((own.name.as_str(), own.icon.as_str()), ("Redes", "D:\\Mías\\redes.msc"));
        assert_eq!(own.open, Some(Opening::App(Launch::Path("D:\\Mías\\redes.msc".into()))));
        assert_ne!(resolve(&catalog, &runs("a.py"), "C:\\python.exe").key, resolve(&catalog, &runs("b.py"), "C:\\python.exe").key);
        assert_eq!(resolve(&catalog, &Identity::default(), MMC).key, "exe:c:\\windows\\system32\\mmc.exe");
    }

    #[test]
    fn a_pinned_app_knows_its_windows() {
        let catalog = catalog();
        let chrome = "app:google-chrome";
        assert!(resolve(&catalog, &window("Chrome"), CHROME).is(chrome, CHROME, CHROME));
        assert!(!resolve(&catalog, &window("Chrome._crx_abc"), CHROME).is(chrome, CHROME, CHROME));
        // Dos entradas del mismo programa: cualquiera de las dos vale.
        let cmd = "C:\\Windows\\System32\\cmd.exe";
        assert!(resolve(&catalog, &Identity::default(), cmd).is("app:node-js-command-prompt", cmd, cmd));
        assert!(!AppRef::default().is("app:calculadora", "", HOST));
    }

    #[test]
    fn reads_what_each_interpreter_runs() {
        let of = |exe: &str, args: &str| script_of(&format!("C:\\Con espacios\\{exe}"), &format!("\"C:\\Con espacios\\{exe}\" {args}"));
        let is = |exe: &str, args: &str, script: &str| assert_eq!(of(exe, args).as_deref(), Some(script), "{exe} {args}");
        is("mmc.exe", "\"C:\\Windows\\system32\\services.msc\" /s", "C:\\Windows\\system32\\services.msc");
        is("mmc.exe", "/a devmgmt.msc", "devmgmt.msc");
        is("powershell.exe", "-NoProfile -ExecutionPolicy Bypass -File \"C:\\mi guion.ps1\" -File otro", "C:\\mi guion.ps1");
        is("PowerShell.exe", "-ex Bypass -w Hidden C:\\a.ps1", "C:\\a.ps1");
        is("pwsh.exe", "C:\\a.ps1 -Command x", "C:\\a.ps1");
        is("javaw.exe", "-Xmx2G -cp a.jar;b.jar com.ejemplo.Editor abrir", "com.ejemplo.Editor");
        is("java.exe", "-Dx=y -jar \"D:\\Mi app\\app.jar\" -cp z", "D:\\Mi app\\app.jar");
        is("pythonw.exe", "-X utf8 -u juego.pyw", "juego.pyw");
        is("python3.12.exe", "-m idlelib.idle", "idlelib.idle");
        is("wscript.exe", "//B aviso.vbs", "aviso.vbs");
        for (exe, args) in [("mmc.exe", ""), ("powershell.exe", "-NoExit"), ("powershell.exe", "-c C:\\a.ps1"), ("powershell.exe", "Get-Date"), ("python.exe", "-c print(1)"), ("java.exe", "-jar"), ("pythonista.exe", "a.py"), ("notepad.exe", "a.py")] {
            assert_eq!(of(exe, args), None, "{exe} {args}");
        }
        assert_eq!(["C:\\x\\mi.guion.ps1", "com.ejemplo.Editor", "idlelib.idle", "app.jar", "suelto"].map(script_name), ["Mi.guion", "Editor", "Idle", "App", "Suelto"]);
    }
}

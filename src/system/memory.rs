//! Quién se lleva la memoria: los procesos, sumados por programa, con lo que gastan a través de la
//! gráfica. Solo cuentas y texto; los datos los trae `platform`.

use super::gpu::GpuUse;
use super::usage::pretty_exe;
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub pid: u32,
    /// Quién lo abrió, si sigue siendo el mismo: Windows reutiliza los números.
    pub parent: u32,
    /// Cuándo nació, en décimas de microsegundo desde 1601. Con `pid`, no hay dos iguales.
    pub born: i64,
    /// Sesión de Windows. En la 0 van los servicios.
    pub session: u32,
    pub name: String,
    /// Lo que solo usa él y está en la RAM: la columna Memoria del Administrador de tareas. Lo que
    /// comparte con otros (bibliotecas, sobre todo) se contaría una vez por proceso.
    pub private: u64,
    /// Todo lo que ha pedido, aunque esté en el disco o aún sin estrenar.
    pub asked: u64,
}

/// Todos los procesos de un mismo ejecutable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub name: String,
    pub count: usize,
    pub private: u64,
    pub asked: u64,
    /// RAM que gasta a través de cada gráfica, por su clave. No sale en su fila del Administrador de tareas.
    pub graphics: Vec<(String, u64)>,
}

impl Program {
    pub fn by_graphics(&self) -> u64 {
        self.graphics.iter().map(|(_, bytes)| bytes).sum()
    }

    /// La RAM que ocupa ahora.
    pub fn in_ram(&self) -> u64 {
        self.private + self.by_graphics()
    }

    /// Lo que ha pedido. Lo de la gráfica puede ir ya dentro, según el controlador: no se suma.
    pub fn wanted(&self) -> u64 {
        self.asked.max(self.in_ram())
    }

    pub fn label(&self) -> String {
        match self.name.to_lowercase().as_str() {
            "svchost.exe" => "Servicios de Windows".into(),
            "msmpeng.exe" => "Antivirus de Windows".into(),
            "explorer.exe" => "Explorador de Windows".into(),
            vm if vm.starts_with("vmmem") => "Máquina virtual".into(),
            _ => pretty_exe(&self.name),
        }
    }
}

/// La memoria del equipo entero, en bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    pub total: u64,
    pub free: u64,
    /// Lo que han pedido entre todos; con archivo de paginación puede ser más de la que hay.
    pub committed: u64,
    /// Tamaño del archivo de paginación. 0: no hay; `None`: no se sabe.
    pub paging_file: Option<u64>,
    /// Lo que hay ahora mismo en él.
    pub paged: u64,
}

/// Partes de Windows que salen como procesos y no son un programa de nadie.
const NOT_PROGRAMS: [&str; 6] = ["", "System", "Secure System", "Registry", "MemCompression", "Memory Compression"];

/// Suma los procesos de cada ejecutable, de lo que más ocupa a lo que menos.
pub fn by_program(processes: Vec<Process>, graphics: &GpuUse) -> Vec<Program> {
    let mut found: HashMap<String, Program> = HashMap::new();
    let mut owner: HashMap<u32, String> = HashMap::new();
    for process in processes.into_iter().filter(|p| !NOT_PROGRAMS.contains(&p.name.as_str())) {
        let key = process.name.to_lowercase();
        owner.insert(process.pid, key.clone());
        let program = found.entry(key).or_insert_with(|| Program { name: process.name, ..Default::default() });
        program.count += 1;
        program.private += process.private;
        program.asked += process.asked;
    }
    for (pid, card, bytes) in &graphics.by_process {
        let Some(program) = owner.get(pid).and_then(|key| found.get_mut(key)) else { continue };
        match program.graphics.iter_mut().find(|(key, _)| key == card) {
            Some((_, sum)) => *sum += bytes,
            None => program.graphics.push((card.clone(), *bytes)),
        }
    }
    let mut list: Vec<Program> = found.into_values().collect();
    for (card, bytes) in list.iter_mut().flat_map(|p| p.graphics.iter_mut()) {
        // Windows a veces sigue contándole a un proceso lo que ya ha soltado; el total de la gráfica sí es bueno.
        if let Some(whole) = graphics.by_card.get(card) {
            *bytes = (*bytes).min(*whole);
        }
    }
    list.sort_by(|a, b| b.in_ram().cmp(&a.in_ram()).then_with(|| a.name.cmp(&b.name)));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn process(pid: u32, name: &str, private: u64, asked: u64) -> Process {
        Process { pid, name: name.into(), private: private * MB, asked: asked * MB, ..Default::default() }
    }

    #[test]
    fn processes_add_up_by_program() {
        let list = vec![
            process(0, "", 9000, 9000),
            process(4, "System", 5000, 5000),
            process(8, "MemCompression", 3000, 3000),
            process(10, "Navegador.exe", 400, 900),
            process(11, "navegador.exe", 200, 300),
            process(20, "dibujo.exe", 50, 60),
            process(30, "nota.exe", 90, 100),
        ];
        let graphics = GpuUse {
            by_process: vec![(20, "luid_a".into(), 500 * MB), (20, "luid_a".into(), 350 * MB), (20, "luid_b".into(), MB), (10, "luid_a".into(), 9000 * MB), (99, "luid_a".into(), MB)],
            by_card: HashMap::from([("luid_a".to_string(), 860 * MB)]),
        };
        let programs = by_program(list, &graphics);
        assert_eq!(programs.iter().map(|p| (p.name.as_str(), p.count)).collect::<Vec<_>>(), [("Navegador.exe", 2), ("dibujo.exe", 1), ("nota.exe", 1)]);
        let (browser, drawing) = (&programs[0], &programs[1]);
        assert_eq!((browser.private, browser.asked), (600 * MB, 1200 * MB));
        // Más de lo que la gráfica entera tiene en uso no puede ser.
        assert_eq!(browser.graphics, [("luid_a".to_string(), 860 * MB)]);
        assert_eq!((drawing.in_ram(), drawing.by_graphics()), (901 * MB, 851 * MB));
        // Lo pedido no lleva lo de la gráfica: cuenta lo que ocupa de verdad.
        assert_eq!(drawing.wanted(), 901 * MB);
        assert_eq!(by_program(Vec::new(), &GpuUse::default()), []);
    }

    #[test]
    fn windows_parts_have_a_name_people_know() {
        let label = |name: &str| Program { name: name.into(), ..Default::default() }.label();
        assert_eq!(label("svchost.exe"), "Servicios de Windows");
        assert_eq!(label("vmmemWSL"), "Máquina virtual");
        assert_eq!(label("editor.exe"), "Editor");
    }
}

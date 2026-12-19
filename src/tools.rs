//! Ordered registry shared by discovery, legacy help and command authorization.
use crate::auth::Rol;
use serde::Serialize;

#[derive(Serialize)]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub min_role: Rol,
    pub accepts_argument: bool,
    pub sensitive: bool,
    pub requires_confirmation: bool,
    pub category: &'static str,
}

impl Tool {
    const fn new(
        id: &'static str,
        name: &'static str,
        description: &'static str,
        min_role: Rol,
        category: &'static str,
    ) -> Self {
        Self {
            id,
            name,
            description,
            min_role,
            category,
            accepts_argument: false,
            sensitive: false,
            requires_confirmation: false,
        }
    }

    pub fn allows(&self, role: Rol) -> bool {
        role == self.min_role || role == Rol::Admin
    }
}

use Rol::{Admin, User};

pub static TOOLS: &[Tool] = &[
    Tool::new(
        "system.ping",
        "PING",
        "Comprueba la conexión",
        User,
        "system",
    ),
    Tool::new(
        "system.time",
        "TIME",
        "Consulta la hora del sistema",
        User,
        "system",
    ),
    Tool::new(
        "system.processes",
        "PROCESOS",
        "Lista hasta diez procesos",
        User,
        "system",
    ),
    Tool::new(
        "system.identity",
        "WHOAMI",
        "Consulta el usuario del sistema",
        User,
        "system",
    ),
    Tool::new(
        "system.info",
        "SYSINFO",
        "Consulta información del sistema",
        User,
        "system",
    ),
    Tool::new(
        "system.status",
        "STATUS",
        "Consulta CPU, memoria y tiempo activo",
        User,
        "system",
    ),
    Tool::new(
        "core.help",
        "HELP",
        "Lista los comandos por rol",
        User,
        "core",
    ),
    Tool::new(
        "core.version",
        "VERSION",
        "Consulta la versión de MeriCore",
        User,
        "core",
    ),
    Tool::new(
        "notes.open",
        "NOTA",
        "Abre el Bloc de notas",
        Admin,
        "notes",
    ),
    Tool::new(
        "app.vscode",
        "VSCODE",
        "Abre Visual Studio Code",
        Admin,
        "app",
    ),
    Tool::new("app.chrome", "CHROME", "Abre Chrome", Admin, "app"),
    Tool {
        accepts_argument: true,
        sensitive: true,
        requires_confirmation: true,
        ..Tool::new(
            "shell.powershell",
            "PS",
            "Ejecuta una acción predefinida",
            Admin,
            "shell",
        )
    },
];

pub fn find(command: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == command)
}

pub fn commands_for(min_role: Rol) -> Vec<&'static str> {
    TOOLS
        .iter()
        .filter(|tool| tool.min_role == min_role)
        .map(|tool| tool.name)
        .collect()
}

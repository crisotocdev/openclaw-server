//! Ordered registry shared by discovery, legacy help and command authorization.
use crate::auth::Rol;
use serde::Serialize;

#[derive(Clone, Copy)]
pub(crate) enum ResultKind {
    Other,
    Clock,
    Account,
    Metrics,
}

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
    /// Only fixed or typed results may precede another model-selected operation.
    #[serde(skip)]
    pub(crate) allows_followup: bool,
    #[serde(skip)]
    pub(crate) agent_description: &'static str,
    #[serde(skip)]
    pub(crate) result_kind: ResultKind,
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
            allows_followup: false,
            agent_description: description,
            result_kind: ResultKind::Other,
        }
    }

    const fn with_controlled_output(mut self) -> Self {
        self.allows_followup = true;
        self
    }

    const fn describe_for_agent(mut self, description: &'static str) -> Self {
        self.agent_description = description;
        self
    }

    const fn with_result(mut self, kind: ResultKind) -> Self {
        self.result_kind = kind;
        self
    }

    fn agent_eligible(&self) -> bool {
        !self.sensitive
            && !self.requires_confirmation
            && !self.accepts_argument
            && self.category != "shell"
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
    )
    .with_controlled_output(),
    Tool::new(
        "system.time",
        "TIME",
        "Consulta la hora del sistema",
        User,
        "system",
    )
    .with_result(ResultKind::Clock)
    .describe_for_agent("Hora y fecha actuales del reloj local de la computadora o PC.")
    .with_controlled_output(),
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
    )
    .with_result(ResultKind::Account)
    .describe_for_agent("Identidad de quien usa el PC. Quién soy, nombre de mi cuenta de Windows o usuario actual."),
    Tool::new(
        "system.info",
        "SYSINFO",
        "Consulta información del sistema",
        User,
        "system",
    )
    .describe_for_agent("Solo especificaciones técnicas del sistema operativo, versión del kernel y arquitectura."),
    Tool::new(
        "system.status",
        "STATUS",
        "Consulta CPU, memoria y tiempo activo",
        User,
        "system",
    )
    .with_result(ResultKind::Metrics)
    .describe_for_agent("Estado general del equipo. Cómo está o cómo funciona mi computador, PC u ordenador. Rendimiento, uso de CPU y memoria RAM.")
    .with_controlled_output(),
    Tool::new(
        "core.help",
        "HELP",
        "Lista los comandos por rol",
        User,
        "core",
    )
    .with_controlled_output(),
    Tool::new(
        "core.version",
        "VERSION",
        "Consulta la versión de MeriCore",
        User,
        "core",
    )
    .with_controlled_output(),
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

pub fn available_to(role: Rol) -> impl Iterator<Item = &'static Tool> {
    TOOLS.iter().filter(move |tool| tool.allows(role))
}

/// V1 only supports zero-argument capabilities. Never offer a shell.
pub(crate) fn agent_tools(role: Rol) -> impl Iterator<Item = &'static Tool> {
    available_to(role).filter(|tool| tool.agent_eligible())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_and_confirmation_flags_independently_exclude_agent_tools() {
        let mut tool = Tool::new("test", "TEST", "Test", Admin, "system");
        assert!(tool.agent_eligible());
        tool.sensitive = true;
        assert!(!tool.agent_eligible());
        tool.sensitive = false;
        tool.requires_confirmation = true;
        assert!(!tool.agent_eligible());
    }
}

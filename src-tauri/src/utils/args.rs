use gumdrop::Options;

#[derive(Debug, Clone, Options)]
pub struct Args {
    #[options(help = "Show this help message")]
    pub help: bool,

    #[options(help = "Launch specific installation by its ID", meta = "ID")]
    pub install: Option<String>,

    #[options(free)]
    pub command: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Launch(String),
    List,
    Status,
    Doctor,
    Repair,
    Invalid(String),
}

impl Args {
    pub fn parse() -> Self {
        Args::parse_args_default_or_exit()
    }

    pub fn cli_command(&self) -> Option<CliCommand> {
        let command = self.command.first()?;
        match command.as_str() {
            "launch" => self
                .command
                .get(1)
                .map(|game| CliCommand::Launch(game.clone()))
                .or_else(|| Some(CliCommand::Invalid("launch requires <game>".to_string()))),
            "list" => Some(CliCommand::List),
            "status" => Some(CliCommand::Status),
            "doctor" => Some(CliCommand::Doctor),
            "repair" => Some(CliCommand::Repair),
            _ => Some(CliCommand::Invalid(format!("unknown command: {command}"))),
        }
    }

    pub fn is_cli(&self) -> bool {
        self.cli_command().is_some()
    }
}

pub fn get_launch_install(args: &Args) -> Option<String> {
    args.install.clone()
}

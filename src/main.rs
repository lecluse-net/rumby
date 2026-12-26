#![cfg_attr(windows, windows_subsystem = "windows")]

mod audio;
#[cfg(feature = "desktop")]
mod desktop;
mod media;
mod platform;
mod source;

use std::env;
use std::ffi::OsString;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, ExitStatus};

use audio::{AudioFormat, OutputFormat};
use media::MediaInput;
use source::Source;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[cfg(target_os = "macos")]
const HELP: &str = "Rumby · Core Audio
  rumby file CHEMIN [--rate HZ] [--inspect] [--start SECONDES]
  rumby emby ID [--rate HZ] [--inspect] [--start SECONDES]";

#[cfg(not(any(windows, target_os = "macos")))]
const HELP: &str = "Rumby, lecteur audio pour Emby et PipeWire

Usage :
  rumby emby ID [--target NOM] [--rate HZ] [--shared] [--inspect] [--verbose]
  rumby file CHEMIN [--target NOM] [--rate HZ] [--shared] [--inspect] [--verbose]

Emby lit EMBY_URL et EMBY_TOKEN dans l’environnement.
--target choisit la sortie PipeWire par nom de nœud ou numéro de série.
--rate choisit la fréquence de sortie. Par défaut, la fréquence source est demandée.
--shared autorise le rééchantillonnage par PipeWire en sortie partagée.
--inspect affiche le format source et le format demandé, puis quitte.
--start SECONDES commence la lecture à la position indiquée.
--verbose affiche les diagnostics détaillés de PipeWire.";

#[cfg(windows)]
const HELP: &str = "Rumby, lecteur audio pour Emby
Usage : rumby file CHEMIN | rumby emby ID
--backend wasapi | wasapi-exclusive | asio
--target ID  --rate HZ | --device-max  --start SECONDES  --inspect  --verbose
Sans --rate ou --device-max, Rumby demande la fréquence source. Emby utilise EMBY_URL et EMBY_TOKEN.";

struct Options {
    source: Source,
    target: Option<String>,
    rate: Option<u32>,
    #[cfg(windows)]
    backend: audio::windows::Backend,
    #[cfg(windows)]
    device_max: bool,
    inspect: bool,
    verbose: bool,
    shared: bool,
    start: f64,
    events: bool,
    meter: bool,
    wait_output: bool,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Self>> {
        let Some(command) = args.next() else {
            return Ok(None);
        };
        if command == "--help" || command == "-h" {
            return Ok(None);
        }
        let source = match command.to_str() {
            #[cfg(feature = "desktop")]
            Some("remote") => Source::Remote(
                string_arg(&mut args, "Source")?,
                string_arg(&mut args, "Piste")?,
            ),
            Some("emby") => Source::Emby(string_arg(&mut args, "Identifiant Emby")?),
            Some("file") => Source::File(PathBuf::from(
                args.next().ok_or("Indiquer le chemin du fichier audio.")?,
            )),
            _ => return Err("Choisir la commande emby ou file. Voir --help.".into()),
        };

        let mut options = Self {
            source,
            target: None,
            rate: None,
            #[cfg(windows)]
            backend: audio::windows::Backend::default(),
            #[cfg(windows)]
            device_max: false,
            inspect: false,
            verbose: false,
            shared: false,
            start: 0.0,
            events: false,
            meter: false,
            wait_output: false,
        };
        while let Some(flag) = args.next() {
            match flag.to_str() {
                Some("--target") => {
                    let target = string_arg(&mut args, "Périphérique audio")?;
                    if target == "0" || target.starts_with('-') {
                        return Err("Identifiant de périphérique audio invalide.".into());
                    }
                    options.target = Some(target);
                }
                Some("--rate") => {
                    let rate = string_arg(&mut args, "Fréquence de sortie")?.parse()?;
                    if !(1..=655_350).contains(&rate) {
                        return Err("La fréquence doit être comprise entre 1 et 655350 Hz.".into());
                    }
                    options.rate = Some(rate);
                }
                #[cfg(windows)]
                Some("--backend") => {
                    options.backend = string_arg(&mut args, "Mode audio")?.parse()?
                }
                #[cfg(windows)]
                Some("--device-max") => options.device_max = true,
                Some("--inspect") => options.inspect = true,
                Some("--verbose") => options.verbose = true,
                Some("--shared") => options.shared = true,
                Some("--events") => options.events = true,
                Some("--meter") => options.meter = true,
                Some("--wait-output") => options.wait_output = true,
                Some("--start") => {
                    let start: f64 = string_arg(&mut args, "Position de départ")?.parse()?;
                    if !start.is_finite() || start < 0.0 {
                        return Err("Position de départ invalide.".into());
                    }
                    options.start = start;
                }
                Some("--help" | "-h") => return Ok(None),
                _ => return Err(format!("Option inconnue {}. Voir --help.", flag.display()).into()),
            }
        }
        #[cfg(windows)]
        if options.device_max && options.rate.is_some() {
            return Err("Choisis --rate ou --device-max.".into());
        }
        Ok(Some(options))
    }
}

fn string_arg(args: &mut impl Iterator<Item = OsString>, name: &str) -> Result<String> {
    args.next()
        .and_then(|arg| arg.into_string().ok())
        .filter(|arg| !arg.is_empty())
        .ok_or_else(|| format!("{name} manquant ou invalide.").into())
}

// Reap every child, including when a later stage fails to start.
struct Process(Child);

impl Process {
    fn start(command: &mut Command) -> io::Result<Self> {
        command.spawn().map(Self).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!(
                    "Impossible de lancer {} ({err})",
                    command.get_program().display()
                ),
            )
        })
    }

    fn wait(&mut self, stage: &str) -> Result<()> {
        check_status(self.0.wait()?, stage)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn check_status(status: ExitStatus, stage: &str) -> Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(format!("Échec {stage} ({status}).").into())
    }
}

fn run() -> Result<()> {
    #[cfg(feature = "desktop")]
    match env::args_os()
        .nth(1)
        .as_deref()
        .and_then(|arg| arg.to_str())
    {
        #[cfg(unix)]
        Some("--rumby-tool-group") => return Ok(desktop::shutdown::guard_tools()?),
        Some("gui") => return desktop::run(),
        #[cfg(any(windows, target_os = "macos"))]
        None => return desktop::run(),
        Some("mcp") => return desktop::run_mcp(),
        _ => {}
    }
    let Some(options) = Options::parse(env::args_os().skip(1))? else {
        println!("{HELP}");
        #[cfg(feature = "desktop")]
        println!(
            "\n  rumby gui    Ouvrir l’interface de bureau\n  rumby mcp    Lancer le serveur MCP stdio"
        );
        return Ok(());
    };

    #[cfg(windows)]
    if options.wait_output {
        let mut ready = [0];
        io::stdin().read_exact(&mut ready)?;
    }
    #[cfg(all(feature = "desktop", unix))]
    if options.wait_output && options.events && env::var_os("RUMBY_GUI_PLAYER").is_some() {
        desktop::shutdown::watch_player()?;
    }
    let input = MediaInput::open(&options.source)?;
    let source = AudioFormat::probe(&input)?;
    if options.start > 0.0 && source.duration > 0.0 && options.start >= source.duration {
        return Err("La position demandée est après la fin de la piste.".into());
    }
    #[cfg(windows)]
    let (options, device) = {
        let mut options = options;
        let device = (options.device_max || !options.inspect)
            .then(|| audio::windows::PlaybackDevice::open(&mut options, &source))
            .transpose()?;
        (options, device)
    };
    let output = OutputFormat::new(&source, options.rate);
    if options.events {
        source.report();
        println!(
            "@output {} {} {}",
            output.rate,
            output.bits(),
            u8::from(output.resamples())
        );
    }
    let bits = if source.bits == 0 {
        String::new()
    } else {
        format!("{} bits / ", source.bits)
    };
    println!(
        "Source {} {bits}{} Hz · {} canal(aux)",
        source.codec, source.rate, source.channels
    );
    #[cfg(not(any(windows, target_os = "macos")))]
    let backend = "PipeWire";
    #[cfg(target_os = "macos")]
    let backend = "Core Audio";
    #[cfg(windows)]
    let backend = options.backend.label();
    println!(
        "Flux demandé à {backend} : PCM {} bits / {} Hz · {} · sortie {}",
        output.bits(),
        output.rate,
        output.processing(),
        options.target.as_deref().unwrap_or("par défaut"),
    );
    if options.inspect {
        return Ok(());
    }

    #[cfg(not(windows))]
    if options.wait_output {
        let mut ready = [0];
        io::stdin().read_exact(&mut ready)?;
    }
    #[cfg(not(windows))]
    audio::play(&input, &source, output, &options)?;
    #[cfg(windows)]
    if let Some(device) = device {
        audio::windows::play(&input, &source, output, &options, device)?;
    }
    println!("Lecture terminée · format matériel non confirmé");
    Ok(())
}

fn main() -> ExitCode {
    #[cfg(windows)]
    platform::attach_parent_console();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

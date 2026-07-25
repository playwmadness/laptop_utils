use std::{
    os::unix::process::CommandExt,
    process::{Command, exit},
    str::FromStr,
};

use clap::{Args, Parser, ValueEnum};

const FWTOOL: &str = "/usr/bin/framework_tool";
const RYZENADJ: &str = "/usr/bin/ryzenadj";
const POWERCTL: &str = "/usr/bin/powerprofilesctl";
const IW: &str = "/usr/bin/iw";

#[derive(Parser, Debug)]
#[command(arg_required_else_help = true)]
struct Cli {
    #[command(flatten)]
    config: Config,
    preset: Option<Preset>,
}
impl Cli {
    fn into_config(self) -> Config {
        let Self { config: c, preset } = self;
        let Some(p) = preset.map(Preset::config) else {
            return c;
        };
        macro_rules! fuse {
            ($($f:ident),*) => {
                Config { $($f: c.$f.or(p.$f)),* }
            };
        }
        fuse!(fans, temp, profile, wifi_power_save)
    }
}

#[derive(Args, Debug, Default)]
struct Config {
    #[arg(long, short, value_parser = clap::value_parser!(FanMode))]
    /// [possible values: auto, rpm:<N>, duty:<N>]
    fans: Option<FanMode>,

    #[arg(long, short, value_parser = clap::value_parser!(u8).range(45..=95))]
    /// Target cpu temperature
    temp: Option<u8>,

    #[arg(long, short)]
    profile: Option<Profile>,

    #[arg(long, short)]
    wifi_power_save: Option<Toggle>,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Toggle {
    On,
    Off,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Preset {
    #[value(alias = "xq")]
    ExtraQuiet,
    #[value(alias = "q")]
    Quiet,
    #[value(alias = "c")]
    Cool,
    #[value(alias = "xc")]
    ExtraCool,
    #[value(alias = "m")]
    Mid,
    #[value(alias = "h")]
    Hot,
    #[value(alias = "xh")]
    Crunch,
    #[value(alias = "extra")]
    ExtraCrunch,
}
impl Preset {
    const fn config(self) -> Config {
        match self {
            Self::ExtraQuiet => Config {
                fans: Some(FanMode::Rpm(3000)),
                temp: Some(45),
                profile: Some(Profile::PowerSaver),
                wifi_power_save: Some(Toggle::On),
            },
            Self::Quiet => Config {
                fans: Some(FanMode::Rpm(3800)),
                temp: Some(50),
                profile: Some(Profile::PowerSaver),
                wifi_power_save: Some(Toggle::On),
            },
            Self::Cool => Config {
                fans: Some(FanMode::Rpm(4500)),
                temp: Some(55),
                profile: Some(Profile::PowerSaver),
                wifi_power_save: Some(Toggle::On),
            },
            Self::ExtraCool => Config {
                fans: Some(FanMode::Duty(65)),
                temp: Some(50),
                profile: Some(Profile::PowerSaver),
                wifi_power_save: Some(Toggle::On),
            },
            Self::Mid => Config {
                fans: Some(FanMode::Auto),
                temp: Some(65),
                profile: Some(Profile::Balanced),
                wifi_power_save: Some(Toggle::On),
            },
            Self::Hot => Config {
                fans: Some(FanMode::Auto),
                temp: Some(95),
                profile: Some(Profile::Performance),
                wifi_power_save: Some(Toggle::Off),
            },
            Self::Crunch => Config {
                fans: Some(FanMode::Duty(80)),
                temp: Some(95),
                profile: Some(Profile::Performance),
                wifi_power_save: Some(Toggle::Off),
            },
            Self::ExtraCrunch => Config {
                fans: Some(FanMode::Duty(100)),
                temp: Some(95),
                profile: Some(Profile::Performance),
                wifi_power_save: Some(Toggle::Off),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum FanMode {
    Auto,
    Rpm(u16),
    Duty(u8),
}
impl FanMode {
    fn pretty_string(&self) -> String {
        match self {
            FanMode::Auto => String::from("auto"),
            FanMode::Rpm(rpm) => format!("{rpm} rpm"),
            FanMode::Duty(duty) => format!("{duty}%"),
        }
    }
}
impl FromStr for FanMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut parts = s.splitn(2, ':');
        let mode = parts
            .next()
            .expect("str::splitn always has at least one element");
        let val = parts.next();

        macro_rules! parse {
            ($typ:ty, $val:expr, $range:expr) => {
                $val.ok_or_else(|| {
                    format!(
                        "{} requires a value, e.g. {0}:{}",
                        mode,
                        *$range.start() / 2 + *$range.end() / 2
                    )
                })
                .and_then(|x| {
                    str::parse::<$typ>(x).map_err(|e| match e.kind() {
                        std::num::IntErrorKind::PosOverflow
                        | std::num::IntErrorKind::NegOverflow => {
                            format!("{} is not in {}", x, stringify!($range),)
                        }
                        _ => format!("invalid {mode} value: {e}"),
                    })
                })
                .and_then(|x| {
                    if $range.contains(&x) {
                        Ok(x)
                    } else {
                        Err(format!("{} is not in {}", x, stringify!($range),))
                    }
                })
            };
        }

        match (mode, val) {
            ("auto", None) => Ok(Self::Auto),
            ("rpm", val) => parse!(u16, val, 0..=8000).map(FanMode::Rpm),
            ("duty", val) => parse!(u8, val, 0..=100).map(FanMode::Duty),
            _ => Err(format!(
                "unknown fan mode: {mode} (expected auto, rpm:<N>, duty:<N>)"
            )),
        }
    }
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Profile {
    #[value(alias = "save", alias = "ps", alias = "s")]
    PowerSaver,
    #[value(alias = "bal", alias = "b")]
    Balanced,
    #[value(alias = "perf", alias = "p")]
    Performance,
}
impl Profile {
    const fn str(self) -> &'static str {
        match self {
            Profile::PowerSaver => "power-saver",
            Profile::Balanced => "balanced",
            Profile::Performance => "performance",
        }
    }
}

fn main() {
    let Config {
        fans,
        temp,
        profile,
        wifi_power_save,
    } = Cli::parse().into_config();

    if (fans.is_some() || temp.is_some() || wifi_power_save.is_some())
        && unsafe { libc::geteuid() } != 0
    {
        eprintln!("Error: root privileges required");
        exit(1);
    }

    let mut fail = false;

    if let Some(state) = wifi_power_save {
        let state = match state {
            Toggle::On => "on",
            Toggle::Off => "off",
        };
        let res = Command::new(IW)
            .args(["dev", "wlan0", "set", "power_save", state])
            .env_clear()
            .status()
            .map(|x| x.success());
        match res {
            Err(ref err) => eprintln!("Failed to update wifi power_save state: {err}"),
            Ok(false) => eprintln!("Failed to update wifi power_save state"),
            Ok(true) => println!("Updated wifi power_save state to {state}"),
        }
        fail = fail || !res.unwrap_or_default();
    }

    if let Some(fans) = fans {
        let mut cmd = Command::new(FWTOOL);
        let res = match fans {
            FanMode::Auto => cmd.arg("--autofanctrl"),
            FanMode::Rpm(rpm) => cmd.arg("--fansetrpm").arg(rpm.to_string()),
            FanMode::Duty(duty) => cmd.arg("--fansetduty").arg(duty.to_string()),
        }
        .env_clear()
        .status()
        .map(|x| x.success());
        match res {
            Err(ref err) => eprintln!("Failed to set fan duty: {err}"),
            Ok(false) => eprintln!("Failed to set fan duty"),
            Ok(true) => println!("Updated fan duty to {}", fans.pretty_string()),
        }
        fail = fail || !res.unwrap_or_default();
    }

    if let Some(temp) = temp {
        let res = Command::new(RYZENADJ)
            .arg("-f")
            .arg(temp.to_string())
            .env_clear()
            .status()
            .map(|x| x.success());
        match res {
            Err(ref err) => eprintln!("Failed to set tctl_temp: {err}"),
            Ok(false) => eprintln!("Failed to set tctl_temp"),
            Ok(true) => println!("Updated tctl_temp to {temp}"),
        }
        fail = fail || !res.unwrap_or_default();
    }

    if let Some(profile) = profile {
        let real_uid = unsafe { libc::getuid() };
        let res = Command::new(POWERCTL)
            .args(["set", profile.str()])
            .uid(real_uid)
            .status()
            .map(|x| x.success());
        match res {
            Err(ref err) => eprintln!("Failed to set power profile: {err}"),
            Ok(false) => eprintln!("Failed to set power profile"),
            Ok(true) => println!("Updated power profile to {}", profile.str()),
        }
        fail = fail || !res.unwrap_or_default();
    }

    if fail {
        exit(1);
    }
}

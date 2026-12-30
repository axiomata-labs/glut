//! `glut sandbox` (T59): how the commands Glut runs are held — the same as `/sandbox` in the terminal UI. A command
//! Glut runs is refused every change: the switch is the owner's word alone.

use std::process::ExitCode;

use clap::{Subcommand, ValueEnum};

use crate::sandbox::choices::Choices;

/// What `glut sandbox` does.
#[derive(Subcommand)]
pub enum SandboxCommand {
    /// Shows the sandbox here and whether git folders are read-only to the commands Glut runs.
    Show,
    /// Sets whether the commands Glut runs may write git folders (read-only: none commits from the sandbox).
    Git {
        /// read-only or writable.
        #[arg(value_enum)]
        mode: GitMode,
    },
    /// Sets whether the commands Glut runs may run without a sandbox (on: none does where there is none).
    Required {
        /// on or off.
        #[arg(value_enum)]
        mode: OnOff,
    },
    /// Opens one of macOS's services to the commands Glut runs, by its name, or shuts it again.
    Service {
        /// allow or remove.
        #[arg(value_enum)]
        change: ServiceChange,
        /// Its name, as in com.apple.metadata.mds.
        name: String,
    },
}

/// What is done with a service.
#[derive(Clone, Copy, ValueEnum)]
pub enum ServiceChange {
    // Commands reach it from now on (not a doc comment: clap would show it untranslated in the help).
    Allow,
    // Commands no longer reach it.
    Remove,
}

/// A switch's two ways.
#[derive(Clone, Copy, ValueEnum)]
pub enum OnOff {
    On,
    Off,
}

/// What the commands Glut runs may do with git folders.
#[derive(Clone, Copy, ValueEnum)]
pub enum GitMode {
    // No command writes a git folder (not a doc comment: clap would show it untranslated in the help).
    ReadOnly,
    // Commands may write git folders, commits too.
    Writable,
}

/// Runs one `glut sandbox` command.
pub fn run(command: SandboxCommand) -> ExitCode {
    let home = match crate::permissions::settings::home_dir() {
        Ok(home) => home,
        Err(err) => return fail(&err.to_string()),
    };
    match command {
        SandboxCommand::Show => {
            // The owner's settings may have switched it off: `sandbox.enabled`.
            let enabled = std::env::current_dir()
                .ok()
                .and_then(|cwd| crate::permissions::settings::load(&home, &cwd, false).ok())
                .is_none_or(|loaded| loaded.sandbox.enabled);
            match crate::sandbox::unavailable() {
                _ if !enabled => println!("{}", say!(sandbox_off)),
                Some(why) => println!("{}", say!(sandbox_missing, why = why)),
                None => println!("{}", say!(sandbox_on, kind = crate::sandbox::mechanism())),
            }
            match Choices::load(&home) {
                Ok(choices) if choices.git_read_only => println!("{}", say!(sandbox_git_read_only)),
                Ok(_) => println!("{}", say!(sandbox_git_writable)),
                Err(err) => println!("{}", say!(sandbox_unreadable, reason = err.to_string())),
            }
            if Choices::in_force(&home).required {
                println!("{}", say!(sandbox_required_shown));
            }
            if let Some(services) = services_shown(&home, "glut sandbox").filter(|_| enabled) {
                println!("{services}");
            }
            ExitCode::SUCCESS
        }
        SandboxCommand::Git { .. }
        | SandboxCommand::Required { .. }
        | SandboxCommand::Service { .. }
            if std::env::var_os(crate::tools::shell::SANDBOXED_ENV).is_some() =>
        {
            fail(say!(sandbox_owners_only))
        }
        SandboxCommand::Git { mode } => {
            // The other switch stays as it stands.
            let mut choices = Choices::to_change(&home);
            choices.git_read_only = matches!(mode, GitMode::ReadOnly);
            save(
                &home,
                &choices,
                if choices.git_read_only {
                    say!(sandbox_git_now_read_only)
                } else {
                    say!(sandbox_git_now_writable)
                },
            )
        }
        SandboxCommand::Required { mode } => {
            let mut choices = Choices::to_change(&home);
            choices.required = matches!(mode, OnOff::On);
            save(
                &home,
                &choices,
                if choices.required {
                    say!(sandbox_required_now_on)
                } else {
                    say!(sandbox_required_now_off)
                },
            )
        }
        SandboxCommand::Service { change, name } => match service(&home, change, &name) {
            Ok(done) => {
                println!("{done}");
                ExitCode::SUCCESS
            }
            Err(why) => fail(&why),
        },
    }
}

/// Opens the service `name` of macOS to the commands Glut runs, or shuts it again: what was done. For `glut sandbox` and
/// `/sandbox` alike.
///
/// # Errors
///
/// Why it was not, in the owner's language.
pub fn service(
    home: &std::path::Path,
    change: ServiceChange,
    name: &str,
) -> Result<String, String> {
    use crate::sandbox::services::{self, Unfit};
    if !cfg!(target_os = "macos") {
        return Err(say!(sandbox_service_only_macos).into());
    }
    // Of a file that cannot be read nobody knows what else the owner opened: it is left as it is.
    let mut choices = Choices::load(home).map_err(|err| err.to_string())?;
    let done = match change {
        ServiceChange::Allow => {
            services::check(name).map_err(|unfit| match unfit {
                Unfit::NoName => say!(sandbox_service_no_name, name = name),
                Unfit::Open => say!(sandbox_service_open_already, name = name),
                Unfit::StaysShut => say!(sandbox_service_stays_shut, name = name),
                Unfit::Keychain => say!(sandbox_service_keychain, name = name),
            })?;
            if choices.services.iter().any(|open| open == name) {
                return Err(say!(sandbox_service_open_already, name = name));
            }
            if choices.services.len() >= services::MOST {
                return Err(say!(sandbox_service_too_many, most = services::MOST));
            }
            choices.services.push(name.to_owned());
            say!(sandbox_service_opened, name = name)
        }
        ServiceChange::Remove => {
            let before = choices.services.len();
            choices.services.retain(|open| open != name);
            if choices.services.len() == before {
                return Err(say!(sandbox_service_not_open, name = name));
            }
            say!(sandbox_service_shut, name = name)
        }
    };
    choices.save(home).map_err(|err| err.to_string())?;
    Ok(done)
}

/// Which of macOS's services commands reach, for `glut sandbox show` and `/sandbox`, which `how` names. `None` on the
/// other systems, where there are none to choose among.
pub fn services_shown(home: &std::path::Path, how: &str) -> Option<String> {
    if !cfg!(target_os = "macos") || crate::sandbox::unavailable().is_some() {
        return None;
    }
    let opened = Choices::load(home).map_or_else(|_| Vec::new(), |choices| choices.services);
    let opened: Vec<&str> = crate::sandbox::services::counted(&opened).collect();
    let mut shown = match opened.is_empty() {
        true => say!(sandbox_services_none, how = how),
        false => say!(
            sandbox_services_opened,
            names = opened.join(", "),
            how = how
        ),
    };
    if !crate::sandbox::asked::is_heard() {
        shown.push('\n');
        shown.push_str(say!(sandbox_services_unheard));
    }
    Some(shown)
}

/// Keeps `choices` and says `done`.
fn save(home: &std::path::Path, choices: &Choices, done: &str) -> ExitCode {
    match keep(home, choices, done) {
        Ok(done) => {
            println!("{done}");
            ExitCode::SUCCESS
        }
        Err(why) => fail(&why),
    }
}

/// Keeps `choices` after a switch was set ([`Choices::to_change`]): `done`, and where the file could not be read, that
/// the services it may have named are shut now. For `glut sandbox` and `/sandbox` alike.
///
/// # Errors
///
/// Why they were not kept.
pub fn keep(home: &std::path::Path, choices: &Choices, done: &str) -> Result<String, String> {
    let lost = cfg!(target_os = "macos") && Choices::load(home).is_err();
    choices.save(home).map_err(|err| err.to_string())?;
    Ok(match lost {
        true => format!("{done}\n{}", say!(sandbox_services_lost)),
        false => done.to_owned(),
    })
}

fn fail(message: &str) -> ExitCode {
    eprintln!("glut sandbox: {message}");
    ExitCode::from(1)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_owner_opens_a_service_by_its_name_and_shuts_it_again() {
        let home = std::env::temp_dir().join(format!("glut-cli-services-{}", std::process::id()));
        crate::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mds = "com.apple.metadata.mds";
        let opened = || Choices::load(&home).unwrap().services;
        let allow = |name: &str| service(&home, ServiceChange::Allow, name);
        let remove = |name: &str| service(&home, ServiceChange::Remove, name);
        // The other choices stay as they are.
        let git = Choices {
            git_read_only: true,
            ..Choices::default()
        };
        git.save(&home).unwrap();
        assert!(allow(mds).unwrap().contains(mds) && opened() == [mds]);
        assert!(Choices::load(&home).unwrap().git_read_only);
        for refused in [
            mds,
            "com.apple.FSEvents",
            "com.apple.pasteboard.1",
            "com.apple.SecurityServer",
            "x",
            "a b.c",
        ] {
            assert!(allow(refused).is_err(), "{refused}");
        }
        assert_eq!(opened(), [mds]);
        for at in 1..crate::sandbox::services::MOST {
            allow(&format!("com.example.s{at}")).unwrap();
        }
        assert!(allow("com.example.more").is_err());
        assert!(remove("com.example.more").is_err());
        assert!(remove(mds).unwrap().contains(mds) && !opened().contains(&mds.to_owned()));
        std::fs::write(Choices::path(&home), "{ not json").unwrap();
        assert!(allow(mds).is_err() && remove("com.example.s1").is_err());
        assert_eq!(
            std::fs::read_to_string(Choices::path(&home)).unwrap(),
            "{ not json"
        );
        // A switch makes the file whole again, and says what went with it.
        let switched = |done| keep(&home, &Choices::to_change(&home), done).unwrap();
        assert!(switched("done").lines().count() == 2 && opened().is_empty());
        assert_eq!(switched("done"), "done");
        let by_hand = Choices {
            services: vec![mds.into(), "com.apple.replayd".into()],
            ..Choices::default()
        };
        by_hand.save(&home).unwrap();
        if let Some(shown) = services_shown(&home, "/sandbox") {
            assert!(shown.contains(mds) && !shown.contains("replayd"), "{shown}");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }
}

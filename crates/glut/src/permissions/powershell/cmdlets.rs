//! What a cmdlet means in the words of a POSIX system, which the rest of the gate reads: `Remove-Item -Recurse build`
//! is `rm -r build`, `Get-ChildItem -Filter *.log` a `find . -maxdepth 1 -name *.log`.
//!
//! Not a translation to run: only what the gate asks about counts — which files a command reads, writes over or takes,
//! and whether what it does reaches past the folder. A parameter is bound as PowerShell does, by its name, one of its
//! short names or the beginning of one; where that fails every word counts as a file, so what is not known is asked
//! about rather than let through.

use super::{Arg, CALLS, Call, JOB, Language, REDEFINES, RUNS_TEXT, STARTS, Whence};
use crate::permissions::command::base;

/// What a command means.
#[derive(Debug, Default)]
pub(super) struct Meaning {
    pub words: Vec<Arg>,
    /// Why the rules cannot read it.
    pub why: Option<&'static str>,
    /// Its words may hide a command; `None` in it: any of the text may.
    pub suspect: Option<Option<String>>,
    pub nested: Option<(Language, String)>,
    /// A word that does not show may change what it does: not so for one that only prints its words.
    pub words_matter: bool,
    /// Git or a program is pointed at another place than the folder's.
    pub elsewhere: bool,
}

/// What a cmdlet does with its parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    /// Reads the files it is given.
    Looks,
    /// The same, or searches the lines it is handed.
    Searches,
    /// Hands on the files it is given, as they are.
    Names,
    /// Lists files.
    Lists,
    /// Hands on what it reads, some of it or in another order.
    Passes,
    /// Only says something, or works something out.
    Says,
    /// Changes the folder.
    Goes(&'static str),
    Deletes,
    /// Writes a file anew, or at its end where told to.
    Writes,
    Adds,
    Empties,
    Copies,
    Moves,
    Renames,
    Makes,
    MakesFolder,
    Packs,
    Unpacks,
    Fetches,
    Starts,
    RunsText,
    RunsBlock,
    /// Gives a command another name.
    Redefines,
    /// Sets a file's attributes or an entry of the registry.
    Sets,
    Stops,
}

/// A cmdlet: its name and short names, its parameters (`name|short`, with `=` where it takes a value, with `~` where
/// only the file system adds it: shortened, the others come first), which of them the words without a name fill, and
/// what it does.
struct Cmdlet {
    names: &'static [&'static str],
    takes: &'static str,
    places: &'static [&'static str],
    does: Does,
}

const fn cmdlet(
    names: &'static [&'static str],
    takes: &'static str,
    places: &'static [&'static str],
    does: Does,
) -> Cmdlet {
    Cmdlet {
        names,
        takes,
        places,
        does,
    }
}

/// The parameters every cmdlet has.
const COMMON: &str = "verbose|vb debug|db erroraction|ea= warningaction|wa= informationaction|infa= \
                      progressaction|proga= errorvariable|ev= warningvariable|wv= informationvariable|iv= \
                      outvariable|ov= outbuffer|ob= pipelinevariable|pv= whatif|wi confirm|cf";

const CMDLETS: &[Cmdlet] = &[
    cmdlet(
        &["get-content", "gc", "cat", "type"],
        "path= literalpath|pspath|lp= readcount= totalcount|first|head= tail|last= filter= include= exclude= force \
         credential= ~raw ~delimiter= ~wait ~encoding= ~asbytestream ~stream=",
        &["path"],
        Does::Looks,
    ),
    cmdlet(
        &["select-string", "sls"],
        "pattern= path= literalpath|pspath|lp= inputobject= simplematch casesensitive quiet list include= exclude= \
         notmatch allmatches encoding= context= raw noemphasis culture=",
        &["pattern", "path"],
        Does::Searches,
    ),
    cmdlet(
        &["get-item", "gi"],
        "path= literalpath|pspath|lp= filter= include= exclude= force stream= credential=",
        &["path"],
        Does::Names,
    ),
    cmdlet(
        &["get-itemproperty", "gp", "get-itempropertyvalue", "gpv"],
        "path= literalpath|pspath|lp= name= filter= include= exclude= credential=",
        &["path", "name"],
        Does::Looks,
    ),
    cmdlet(
        &["test-path"],
        "path= literalpath|pspath|lp= pathtype|type= isvalid filter= include= exclude= olderthan= newerthan= \
         credential=",
        &["path"],
        Does::Looks,
    ),
    cmdlet(
        &["resolve-path", "rvpa", "convert-path", "cvpa"],
        "path= literalpath|pspath|lp= relative relativebasepath= force credential=",
        &["path"],
        Does::Names,
    ),
    cmdlet(
        &["get-filehash"],
        "path= literalpath|pspath|lp= algorithm= inputstream=",
        &["path", "algorithm"],
        Does::Looks,
    ),
    cmdlet(
        &["import-csv", "ipcsv"],
        "path= delimiter= literalpath|pspath|lp= useculture header= encoding=",
        &["path", "delimiter"],
        Does::Looks,
    ),
    cmdlet(
        &["format-hex", "fhx"],
        "path= literalpath|pspath|lp= inputobject= encoding= count= offset= raw",
        &["path"],
        Does::Looks,
    ),
    cmdlet(
        &["get-acl"],
        "path= literalpath|pspath|lp= inputobject= audit filter= include= exclude= allcentralaccesspolicies",
        &["path"],
        Does::Looks,
    ),
    cmdlet(
        &["get-childitem", "gci", "dir", "ls"],
        "path= literalpath|pspath|lp= filter= include= exclude= recurse|s depth= force name \
         ~attributes= ~followsymlink ~directory|ad ~file|af ~hidden|ah|h ~readonly|ar ~system|as",
        &["path", "filter"],
        Does::Lists,
    ),
    cmdlet(
        &[
            "where-object",
            "where",
            "?",
            "select-object",
            "select",
            "sort-object",
            "sort",
            "get-unique",
            "gu",
        ],
        "",
        &[],
        Does::Passes,
    ),
    cmdlet(
        &[
            "foreach-object",
            "foreach",
            "%",
            "write-output",
            "echo",
            "write",
            "write-host",
            "write-error",
            "write-warning",
            "write-verbose",
            "write-information",
            "write-debug",
            "write-progress",
            "out-string",
            "oss",
            "out-host",
            "oh",
            "out-null",
            "out-default",
            "format-table",
            "ft",
            "format-list",
            "fl",
            "format-wide",
            "fw",
            "format-custom",
            "fc",
            "measure-object",
            "measure",
            "group-object",
            "group",
            "compare-object",
            "compare",
            "diff",
            "convertto-json",
            "convertfrom-json",
            "convertto-csv",
            "convertfrom-csv",
            "convertfrom-stringdata",
            "convertto-html",
            "convertto-xml",
            "join-string",
            "get-date",
            "date",
            "get-location",
            "gl",
            "pwd",
            "get-member",
            "gm",
            "get-command",
            "gcm",
            "get-process",
            "gps",
            "ps",
            "get-service",
            "gsv",
            "get-random",
            "get-host",
            "get-culture",
            "get-uiculture",
            "get-history",
            "ghy",
            "h",
            "history",
            "get-alias",
            "gal",
            "get-module",
            "gmo",
            "get-psdrive",
            "gdr",
            "get-job",
            "gjb",
            "get-verb",
            "get-timezone",
            "gtz",
            "get-uptime",
            "get-computerinfo",
            "get-executionpolicy",
            "split-path",
            "join-path",
            "new-timespan",
            "new-guid",
            "start-sleep",
            "sleep",
            "clear-host",
            "clear",
            "cls",
            "set-strictmode",
        ],
        "",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["set-location", "cd", "chdir", "sl"],
        "path= literalpath|pspath|lp= passthru stackname=",
        &["path"],
        Does::Goes("cd"),
    ),
    cmdlet(
        &["push-location", "pushd"],
        "path= literalpath|pspath|lp= passthru stackname=",
        &["path"],
        Does::Goes("pushd"),
    ),
    cmdlet(
        &["pop-location", "popd"],
        "passthru stackname=",
        &[],
        Does::Goes("popd"),
    ),
    cmdlet(
        &["remove-item", "ri", "rm", "rmdir", "rd", "del", "erase"],
        "path= literalpath|pspath|lp= filter= include= exclude= recurse force credential= stream=",
        &["path"],
        Does::Deletes,
    ),
    cmdlet(
        &["clear-content", "clc"],
        "path= literalpath|pspath|lp= filter= include= exclude= force credential= stream=",
        &["path"],
        Does::Empties,
    ),
    cmdlet(
        &["set-content", "sc"],
        "path= value= literalpath|pspath|lp= passthru filter= include= exclude= force credential= ~nonewline \
         ~encoding= ~asbytestream ~stream=",
        &["path", "value"],
        Does::Writes,
    ),
    cmdlet(
        &["add-content", "ac"],
        "path= value= literalpath|pspath|lp= passthru filter= include= exclude= force credential= ~nonewline \
         ~encoding= ~asbytestream ~stream=",
        &["path", "value"],
        Does::Adds,
    ),
    cmdlet(
        &["out-file"],
        "filepath|path= literalpath|pspath|lp= encoding= append force noclobber|nooverwrite width= nonewline \
         inputobject=",
        &["filepath", "encoding"],
        Does::Writes,
    ),
    cmdlet(
        &["tee-object", "tee"],
        "filepath|path= literalpath|pspath|lp= append inputobject= variable= encoding=",
        &["filepath"],
        Does::Writes,
    ),
    cmdlet(
        &["export-csv", "epcsv"],
        "path= delimiter= literalpath|pspath|lp= inputobject= useculture force noclobber|nooverwrite append \
         includetypeinformation|iti notypeinformation|nti encoding= quotefields|qf= usequotes|uq= noheader",
        &["path", "delimiter"],
        Does::Writes,
    ),
    cmdlet(
        &["export-clixml"],
        "path= literalpath|pspath|lp= depth= inputobject= force noclobber|nooverwrite encoding=",
        &["path"],
        Does::Writes,
    ),
    cmdlet(
        &["start-transcript"],
        "path= literalpath|pspath|lp= outputdirectory= append force noclobber|nooverwrite includeinvocationheader \
         useminimalheader",
        &["path"],
        Does::Writes,
    ),
    cmdlet(
        &["copy-item", "copy", "cp", "cpi"],
        "path= literalpath|pspath|lp= destination= container force filter= include= exclude= recurse passthru \
         credential= fromsession= tosession=",
        &["path", "destination"],
        Does::Copies,
    ),
    cmdlet(
        &["move-item", "move", "mv", "mi"],
        "path= literalpath|pspath|lp= destination= force filter= include= exclude= passthru credential=",
        &["path", "destination"],
        Does::Moves,
    ),
    cmdlet(
        &["rename-item", "ren", "rni"],
        "path= newname= force passthru literalpath|pspath|lp= credential=",
        &["path", "newname"],
        Does::Renames,
    ),
    cmdlet(
        &["new-item", "ni"],
        "path= name= itemtype|type= value|target= force credential=",
        &["path"],
        Does::Makes,
    ),
    cmdlet(
        &["mkdir", "md"],
        "path= name= value= force credential=",
        &["path"],
        Does::MakesFolder,
    ),
    cmdlet(
        &["compress-archive"],
        "path= destinationpath= compressionlevel= passthru literalpath|pspath|lp= update force",
        &["path", "destinationpath"],
        Does::Packs,
    ),
    cmdlet(
        &["expand-archive"],
        "path= destinationpath= literalpath|pspath|lp= force passthru",
        &["path", "destinationpath"],
        Does::Unpacks,
    ),
    cmdlet(
        &["invoke-webrequest", "iwr", "invoke-restmethod", "irm"],
        "",
        &[],
        Does::Fetches,
    ),
    cmdlet(
        &["start-process", "saps", "start"],
        "filepath|path= argumentlist|args= credential= workingdirectory= loaduserprofile|lup nonewwindow|nnw \
         passthru redirectstandarderror|rse= redirectstandardinput|rsi= redirectstandardoutput|rso= verb= \
         windowstyle= wait usenewenvironment environment=",
        &["filepath", "argumentlist"],
        Does::Starts,
    ),
    cmdlet(
        &["invoke-expression", "iex"],
        "command=",
        &["command"],
        Does::RunsText,
    ),
    cmdlet(
        &[
            "invoke-command",
            "icm",
            "measure-command",
            "start-job",
            "sajb",
            "start-threadjob",
        ],
        "",
        &[],
        Does::RunsBlock,
    ),
    cmdlet(
        &[
            "set-alias",
            "sal",
            "new-alias",
            "nal",
            "import-alias",
            "ipal",
        ],
        "",
        &[],
        Does::Redefines,
    ),
    cmdlet(
        &["set-item", "si", "clear-item", "cli"],
        "path= value= literalpath|pspath|lp= force passthru filter= include= exclude= credential=",
        &["path", "value"],
        Does::Sets,
    ),
    cmdlet(
        &[
            "set-itemproperty",
            "sp",
            "new-itemproperty",
            "remove-itemproperty",
            "rp",
            "clear-itemproperty",
            "clp",
            "rename-itemproperty",
            "rnp",
            "copy-itemproperty",
            "cpp",
            "move-itemproperty",
            "mp",
        ],
        "path= name= value= newname= destination= propertytype|type= inputobject= literalpath|pspath|lp= force \
         passthru filter= include= exclude= credential=",
        &["path", "name", "value"],
        Does::Sets,
    ),
    cmdlet(&["stop-process", "kill", "spps"], "", &[], Does::Stops),
];

/// The names of cmdlets whose first is the only one that says what it is: a deny rule for it holds for its short names.
pub(super) fn full_name(words: &[String]) -> Option<Vec<String>> {
    let (first, args) = words.split_first()?;
    let full = known(first)?.full(first)?;
    let mut out = vec![full.to_owned()];
    out.extend(args.iter().cloned());
    Some(out)
}

impl Cmdlet {
    /// The full name behind `name`: the last one before it that has a verb and a noun.
    fn full(&self, name: &str) -> Option<&'static str> {
        let name = plain_name(name);
        let at = self.names.iter().position(|known| *known == name)?;
        self.names[..=at]
            .iter()
            .rev()
            .find(|known| known.contains('-') || ["mkdir"].contains(known))
            .copied()
    }
}

/// A command's name without its module and in small letters (`Microsoft.PowerShell.Management\Get-Item`).
fn plain_name(name: &str) -> String {
    let lower = name.to_lowercase();
    match lower.rsplit_once('\\') {
        // Any other name in front may be a folder's, with a script of the cmdlet's name in it.
        Some((module, name)) if module.starts_with("microsoft.powershell.") => name.to_owned(),
        _ => lower,
    }
}

fn known(name: &str) -> Option<&'static Cmdlet> {
    let name = plain_name(name);
    CMDLETS
        .iter()
        .find(|cmdlet| cmdlet.names.contains(&name.as_str()))
}

/// A parameter as the table tells it.
struct Takes {
    name: &'static str,
    short: Vec<&'static str>,
    valued: bool,
    /// Added by the file system.
    added: bool,
}

fn parameters(takes: &'static str) -> impl Iterator<Item = Takes> {
    takes.split_whitespace().map(|told| {
        let valued = told.ends_with('=');
        let added = told.starts_with('~');
        let mut names = told.trim_matches(['~', '=']).split('|');
        Takes {
            name: names.next().unwrap_or_default(),
            short: names.collect(),
            valued,
            added,
        }
    })
}

/// A cmdlet's words by the parameters they fill.
#[derive(Debug, Default)]
struct Bound {
    on: Vec<&'static str>,
    given: Vec<(&'static str, Vec<Arg>)>,
}

impl Bound {
    fn has(&self, name: &str) -> bool {
        self.on.contains(&name)
    }

    fn values(&self, name: &str) -> &[Arg] {
        self.given
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, values)| values.as_slice())
            .unwrap_or_default()
    }

    /// The files the first of `names` that was given names; those of `-LiteralPath` are no patterns.
    fn files(&self, names: &[&str]) -> Vec<Arg> {
        let given = names.iter().find(|name| !self.values(name).is_empty());
        let Some(name) = given else {
            return Vec::new();
        };
        let exact = !["path", "filepath"].contains(name);
        let files = self.values(name).iter().map(slashed);
        files
            .map(|file| Arg {
                exact: file.exact || exact,
                ..file
            })
            .collect()
    }
}

/// `args` as PowerShell binds them to `cmdlet`; `None` where it knows one of them not, and runs nothing.
fn bind(cmdlet: &Cmdlet, args: &[Arg]) -> Option<Bound> {
    let known: Vec<Takes> = parameters(cmdlet.takes).chain(parameters(COMMON)).collect();
    let find = |written: &str| -> Option<&Takes> {
        let written = written.trim_start_matches('-').to_lowercase();
        known
            .iter()
            .find(|takes| takes.name == written || takes.short.contains(&written.as_str()))
            .or_else(|| {
                let shortened = |added: bool| {
                    let mut all = known
                        .iter()
                        .filter(|takes| takes.added == added && takes.name.starts_with(&written));
                    (all.next(), all.next())
                };
                let of = match shortened(false) {
                    (None, _) => shortened(true),
                    own => own,
                };
                of.0.filter(|_| of.1.is_none())
            })
    };
    let mut bound = Bound::default();
    let mut plain: Vec<Vec<Arg>> = Vec::new();
    let mut at = 0;
    // The words of one value: a comma joins them.
    let value_at = |at: &mut usize| {
        let mut values = Vec::new();
        while let Some(arg) = args.get(*at) {
            values.push(arg.clone());
            *at += 1;
            if !arg.listed {
                break;
            }
        }
        values
    };
    while let Some(arg) = args.get(at) {
        if !arg.parameter {
            plain.push(value_at(&mut at));
            continue;
        }
        at += 1;
        let takes = find(&arg.text)?;
        if takes.valued {
            let mut values = Vec::new();
            match &arg.value {
                Some(value) => {
                    values.push((**value).clone());
                    if value.listed || arg.listed {
                        values.extend(value_at(&mut at));
                    }
                }
                None => {
                    if args.get(at)?.parameter {
                        return None;
                    }
                    values = value_at(&mut at);
                }
            }
            bound.given.push((takes.name, values));
        } else if arg
            .value
            .as_ref()
            .is_none_or(|value| !value.text.eq_ignore_ascii_case("$false") && value.text != "0")
        {
            bound.on.push(takes.name);
        }
    }
    let mut places = cmdlet
        .places
        .iter()
        .filter(|place| {
            // `-LiteralPath x` stands for the path.
            let literal =
                matches!(**place, "path" | "filepath") && !bound.values("literalpath").is_empty();
            bound.values(place).is_empty() && !literal
        })
        .copied()
        .collect::<Vec<_>>()
        .into_iter();
    for values in plain {
        let place = places.next()?;
        bound.given.push((place, values));
    }
    Some(bound)
}

/// A word with every separator of a path as the rest of the gate looks for it.
pub(super) fn slashed(arg: &Arg) -> Arg {
    Arg {
        text: arg.text.replace('\\', "/"),
        ..arg.clone()
    }
}

fn word(text: &str) -> Arg {
    Arg::plain(text)
}

fn words(texts: &[&str]) -> Vec<Arg> {
    texts.iter().map(|text| word(text)).collect()
}

/// Stands for a value of the text itself when it is handed on through a pipe: `'a', 'b' | Remove-Item`.
pub(super) fn listed(values: &[Arg]) -> Vec<Arg> {
    let mut out = words(&["find"]);
    out.extend(values.iter().map(slashed));
    out.extend(words(&["-maxdepth", "0"]));
    out
}

/// The files a command writes by its own words, not by a redirection.
pub(super) fn writes(means: &[Arg]) -> &[Arg] {
    let Some((first, args)) = means.split_first() else {
        return &[];
    };
    match first.text.as_str() {
        "tee" => &args[args.iter().take_while(|arg| arg.text == "-a").count()..],
        "truncate" => args.get(2..).unwrap_or_default(),
        _ => &[],
    }
}

/// Whether `path` begins with the name of a drive, a disk's or one of the shell's own (`C:notes`, `HKLM:/Software`,
/// `FileSystem::/x`).
pub(crate) fn names_a_drive(path: &str) -> bool {
    let of_a_disk = path
        .split_once(':')
        .is_some_and(|(letter, _)| letter.len() == 1 && letter.starts_with(char::is_alphabetic));
    of_a_disk || path.contains("::") || drive(path).is_some()
}

/// Windows' own programs and cmdlets that change the system, whatever their words.
const SYSTEM: [&str; 40] = [
    "diskpart",
    "format",
    "bcdedit",
    "bootsect",
    "stop-computer",
    "restart-computer",
    "msiexec",
    "vssadmin",
    "wbadmin",
    "dism",
    "sfc",
    "runas",
    "gsudo",
    "gpupdate",
    "secedit",
    "auditpol",
    "bitsadmin",
    "cipher",
    "fsutil",
    "mountvol",
    "setx",
    "regedit",
    "regsvr32",
    "rundll32",
    "mshta",
    "wmic",
    "invoke-cimmethod",
    "invoke-wmimethod",
    "set-wmiinstance",
    "set-executionpolicy",
    "set-mppreference",
    "add-mppreference",
    "netsh",
    "wevtutil",
    "clear-eventlog",
    "clear-recyclebin",
    "clear-disk",
    "initialize-disk",
    "format-volume",
    "pnputil",
];

/// What cmdlets that change the system act on: `Register-ScheduledTask`, `New-LocalUser`.
const SYSTEM_NOUNS: [&str; 12] = [
    "service",
    "scheduledtask",
    "scheduledjob",
    "localuser",
    "localgroup",
    "localgroupmember",
    "partition",
    "netfirewallrule",
    "windowsoptionalfeature",
    "windowsfeature",
    "windowscapability",
    "appxpackage",
];

/// Windows' programs that change the system but for the sub-commands that only look.
const SYSTEM_BUT: [(&str, &[&str]); 5] = [
    ("reg", &["query", "compare", "/?"]),
    ("schtasks", &["/query", "/?"]),
    (
        "sc",
        &["query", "queryex", "qc", "getdisplayname", "getkeyname"],
    ),
    ("net", &["view", "statistics", "config", "help", "time"]),
    (
        "winget",
        &[
            "list",
            "search",
            "show",
            "source",
            "--version",
            "-v",
            "--info",
        ],
    ),
];

/// Whether `name` with `args` changes the system: a program of Windows' own, or a cmdlet for one.
pub(crate) fn changes_the_system(name: &str, args: &[String]) -> bool {
    let of_the_system = SYSTEM.contains(&name)
        || name.split_once('-').is_some_and(|(verb, noun)| {
            !["get", "test"].contains(&verb) && SYSTEM_NOUNS.contains(&noun)
        });
    of_the_system
        || SYSTEM_BUT.iter().any(|(program, looks)| {
            let sub = args.first().map(|sub| sub.to_lowercase());
            *program == name && sub.is_some_and(|sub| !looks.contains(&sub.as_str()))
        })
}

/// A command among the `words` of a text the reader could not follow that deletes or changes the system.
pub(crate) fn heavy_among(words: &[String]) -> Option<&'static str> {
    let heavy = words.iter().any(|word| {
        let name = program_name(word);
        let of = known(&name).map(|cmdlet| cmdlet.does);
        matches!(of, Some(Does::Deletes | Does::Empties))
            || changes_the_system(&name, &[])
            || SYSTEM_BUT[..2].iter().any(|(program, _)| *program == name)
            || word.ends_with("::delete")
            || word.ends_with(".delete")
            || word.ends_with("::setenvironmentvariable")
    });
    heavy.then_some("a command it hides may delete or change the system")
}

/// Whether the variable `name` of the environment points git or a program at another place than the folder's.
pub(super) fn points_elsewhere(name: &str) -> bool {
    [
        "git_dir",
        "git_work_tree",
        "git_index_file",
        "git_common_dir",
        "git_object_directory",
        "xdg_config_home",
        "home",
        "userprofile",
    ]
    .contains(&name)
        || name.starts_with("git_config")
}

/// What `call` means.
///
/// `of_files`: what it reads from the pipe are files, not lines.
pub(super) fn meaning(call: &Call, of_files: bool) -> Meaning {
    let Some((first, args)) = call.words.split_first() else {
        return Meaning::default();
    };
    let means = |words: Vec<Arg>| Meaning {
        words,
        words_matter: true,
        ..Meaning::default()
    };
    if first.unknown {
        return Meaning {
            suspect: Some(None),
            ..means(call.words.clone())
        };
    }
    let Some(cmdlet) = known(&first.text) else {
        return of_program(first, args);
    };
    // `sc query`: the program of that name, in the newer PowerShell.
    let of_services = args.first().is_some_and(|arg| {
        let verbs = [
            "query", "queryex", "create", "delete", "start", "stop", "config", "qc", "failure",
        ];
        !arg.parameter && verbs.contains(&arg.text.to_lowercase().as_str())
    });
    if first.text.eq_ignore_ascii_case("sc") && of_services {
        return of_program(first, args);
    }
    match cmdlet.does {
        Does::Says => return says(cmdlet, first, args, call),
        Does::Passes => return passes(args),
        Does::Fetches => return means(fetches(args)),
        Does::RunsBlock => return runs_block(first, args),
        Does::Redefines => {
            return Meaning {
                why: Some(REDEFINES),
                suspect: Some(Some(texts(args))),
                ..means(words(&["alias"]))
            };
        }
        Does::Stops => return means(words(&["pkill"])),
        _ => {}
    }
    let bound = bind(cmdlet, args);
    let sure = bound.is_some();
    // What it cannot bind PowerShell does not run; should it after all, every word may be a file.
    let mut bound = bound.unwrap_or_else(|| Bound {
        on: vec!["recurse", "force"],
        given: vec![(
            cmdlet.places.first().copied().unwrap_or("path"),
            args.iter().filter(|arg| !arg.parameter).cloned().collect(),
        )],
    });
    if bound.has("whatif") {
        return means(words(&["echo"]));
    }
    // A command that is handed its files through the pipe names none.
    let mut files = bound.files(&["path", "filepath", "literalpath"]);
    let handed = files.is_empty() && call.piped;
    let of_registry = files
        .iter()
        .any(|file| drive(&file.text).is_some_and(is_registry));
    let of_shell = !files.is_empty()
        && files
            .iter()
            .all(|file| drive(&file.text).is_some_and(|drive| !is_registry(drive)));
    let looks = matches!(
        cmdlet.does,
        Does::Looks | Does::Searches | Does::Names | Does::Lists | Does::Goes(_)
    );
    if !looks && of_registry {
        return means(words(&["reg", "add"]));
    }
    if !looks && of_shell {
        // `Remove-Item Env:X`, `Set-Item Alias:x`: the shell's own.
        let renames = files
            .iter()
            .any(|file| matches!(drive(&file.text), Some("alias" | "function")));
        let elsewhere = files.iter().any(|file| {
            let (_, name) = file.text.split_once(':').unwrap_or_default();
            points_elsewhere(&name.trim_start_matches('/').to_lowercase())
        });
        return Meaning {
            why: renames.then_some(REDEFINES),
            suspect: (renames && cmdlet.does != Does::Deletes).then(|| Some(texts(args))),
            elsewhere,
            ..means(words(&["echo"]))
        };
    }
    let recursive = bound.has("recurse");
    match cmdlet.does {
        // What it was meant to be given does not show: no reader.
        Does::Looks | Does::Searches | Does::Names if !sure => means(call.words.clone()),
        Does::Searches if !of_files && files.is_empty() => means(words(&["cat"])),
        Does::Looks | Does::Searches => {
            let mut out = by_pipe(handed, &["cat"]);
            out.extend(files);
            means(out)
        }
        // Handed files, it hands them on.
        Does::Names if handed => means(words(&["head"])),
        Does::Names => means(lists(&bound, files, false)),
        Does::Lists if handed && of_files => means(call.words.clone()),
        Does::Lists => {
            let mut out = lists(&bound, files, true);
            if !sure {
                out.push(Arg::hidden());
            }
            means(out)
        }
        Does::Goes(goes) => {
            let mut out = words(&[goes]);
            if files.is_empty() && goes == "cd" {
                out.push(Arg::hidden());
            }
            out.extend(files);
            means(out)
        }
        Does::Deletes => means(deletes(&bound, files, handed, recursive)),
        Does::Empties => {
            let mut out = by_pipe(handed, &["truncate", "-s", "0"]);
            out.extend(files);
            means(out)
        }
        Does::Writes | Does::Adds => {
            // Without a name `Tee-Object -Variable x` writes no file.
            if files.is_empty() && !handed {
                return means(words(&["echo"]));
            }
            if files.is_empty() && !bound.values("variable").is_empty() {
                return means(words(&["echo"]));
            }
            let adds = cmdlet.does == Does::Adds || bound.has("append");
            let mut out = words(if adds { &["tee", "-a"] } else { &["tee"] });
            if files.is_empty() {
                files.push(Arg::hidden());
            }
            let item = files.iter().any(by_item);
            out.extend(files.into_iter().map(placed));
            if item {
                out.splice(0..0, words(&["xargs", "-I{}"]));
            }
            means(out)
        }
        Does::Copies | Does::Moves => {
            let away =
                !bound.values("fromsession").is_empty() || !bound.values("tosession").is_empty();
            if away {
                return Meaning {
                    suspect: Some(Some(texts(args))),
                    ..means(words(&["ssh"]))
                };
            }
            let program: &[&str] = match cmdlet.does {
                Does::Moves => &["mv"],
                _ if recursive => &["cp", "-r"],
                _ => &["cp"],
            };
            let mut to = bound.files(&["destination"]);
            if to.is_empty() {
                to.push(word("."));
            }
            means(brings(program, files, handed, to))
        }
        Does::Renames => {
            let to = bound.files(&["newname"]).pop().unwrap_or_else(Arg::hidden);
            let to = match files.first() {
                Some(from) if !to.unknown && !from.unknown => {
                    let folder = from.text.rsplit_once('/').map(|(folder, _)| folder);
                    word(&folder.map_or(to.text.clone(), |folder| format!("{folder}/{}", to.text)))
                }
                _ => Arg::hidden(),
            };
            means(brings(&["mv"], files, handed, vec![to]))
        }
        Does::Makes | Does::MakesFolder => means(makes(cmdlet.does, &bound, files)),
        Does::Packs => {
            let mut out = words(&["zip"]);
            let to = bound.files(&["destinationpath"]);
            out.extend(to.into_iter().map(|to| {
                if to.unknown || to.text.to_lowercase().ends_with(".zip") {
                    to
                } else {
                    word(&format!("{}.zip", to.text))
                }
            }));
            means(out)
        }
        Does::Unpacks => {
            let mut out = words(&["unzip"]);
            let to = bound.files(&["destinationpath"]);
            let own = files.first().filter(|from| !from.unknown).map(|from| {
                let name = from.text.rsplit('/').next().unwrap_or_default();
                word(name.strip_suffix(".zip").unwrap_or(name))
            });
            out.append(&mut files);
            out.push(word("-d"));
            out.push(to.into_iter().next().or(own).unwrap_or_else(Arg::hidden));
            means(out)
        }
        Does::Starts => starts(&mut bound),
        Does::RunsText => {
            let text = bound.values("command").first();
            match text.filter(|text| !text.unknown) {
                Some(text) => Meaning {
                    why: Some(RUNS_TEXT),
                    nested: Some((Language::PowerShell, text.text.clone())),
                    ..means(words(&["eval"]))
                },
                None => Meaning {
                    why: Some(RUNS_TEXT),
                    suspect: Some(None),
                    ..means(words(&["eval"]))
                },
            }
        }
        Does::Sets => means(words(&["chmod"])),
        _ => means(call.words.clone()),
    }
}

fn texts(args: &[Arg]) -> String {
    let texts: Vec<&str> = args.iter().map(|arg| arg.text.as_str()).collect();
    texts.join(" ")
}

/// Whether a word stands for each of what the pipe or the loop around hands in.
fn by_item(arg: &Arg) -> bool {
    matches!(arg.from, Some(Whence::Item(_)))
}

/// That word as `xargs -I{}` knows it.
fn placed(arg: Arg) -> Arg {
    if by_item(&arg) {
        Arg {
            text: "{}".into(),
            from: arg.from,
            ..Arg::default()
        }
    } else {
        arg
    }
}

/// `program`, behind an `xargs` where it is handed its files through the pipe.
fn by_pipe(handed: bool, program: &[&str]) -> Vec<Arg> {
    let mut out = if handed {
        words(&["xargs"])
    } else {
        Vec::new()
    };
    out.extend(words(program));
    out
}

/// A drive of the shell's own a path begins with (`HKLM:`, `Env:`), in small letters without its colon; none for a
/// disk's one letter.
fn drive(path: &str) -> Option<&str> {
    const DRIVES: [&str; 13] = [
        "hklm",
        "hkcu",
        "hkcr",
        "hku",
        "hkcc",
        "registry",
        "env",
        "alias",
        "function",
        "variable",
        "cert",
        "wsman",
        "microsoft.powershell.core/registry",
    ];
    let (begins, _) = path.split_once(':')?;
    DRIVES
        .iter()
        .find(|drive| drive.eq_ignore_ascii_case(begins))
        .copied()
}

fn is_registry(drive: &str) -> bool {
    !matches!(drive, "env" | "alias" | "function" | "variable")
}

/// One that says something, or runs a block with each of what it reads.
fn says(cmdlet: &Cmdlet, first: &Arg, args: &[Arg], call: &Call) -> Meaning {
    let mut meaning = Meaning {
        words: words(&["echo"]),
        ..Meaning::default()
    };
    let each = cmdlet.full(&first.text) == Some("foreach-object");
    // `… | ForEach-Object Delete` calls that method on each.
    let member = args
        .iter()
        .find(|arg| !arg.parameter && !arg.text.starts_with('{') && !arg.unknown);
    if each && let Some(member) = member {
        let name = member.text.to_lowercase();
        if ["delete", "kill", "moveto", "invoke"].contains(&name.as_str()) {
            meaning.why = Some(CALLS);
            meaning.words = by_pipe(call.piped, &["rm", "-r"]);
        }
    }
    meaning
}

/// One that hands on what it reads: `head`, as long as it hands on the files themselves.
fn passes(args: &[Arg]) -> Meaning {
    let expands = args.iter().position(|arg| {
        arg.parameter
            && arg.text.len() > 3
            && "-expandproperty".starts_with(&arg.text.to_lowercase())
    });
    let property = expands.and_then(|at| args[at].value.as_deref().or(args.get(at + 1)));
    let whole = property.is_none_or(|property| property.text.eq_ignore_ascii_case("fullname"));
    Meaning {
        words: words(if whole { &["head"] } else { &["cut"] }),
        ..Meaning::default()
    }
}

/// `Get-ChildItem` as a `find`; without `inside` it names the files and folders themselves, as `Get-Item` does.
fn lists(bound: &Bound, files: Vec<Arg>, inside: bool) -> Vec<Arg> {
    let mut out = words(&["find"]);
    let recursive = bound.has("recurse") || !bound.values("depth").is_empty();
    let mut names: Vec<Arg> = Vec::new();
    names.extend(bound.values("filter").iter().cloned());
    names.extend(bound.values("include").iter().cloned());
    let mut roots = Vec::new();
    let mut fits = inside;
    // Names alone are read from wherever the next command stands.
    if bound.has("name") && files.iter().any(|file| file.text != ".") {
        roots.push(Arg::hidden());
    }
    for file in files {
        // `src\*.rs`: what lies in `src` by that name.
        let (folder, name) = file.text.rsplit_once('/').unwrap_or((".", &file.text));
        let pattern = !file.unknown && file.is_pattern() && name.contains(['*', '?', '[']);
        fits |= pattern;
        if pattern && !folder.contains(['*', '?', '[']) {
            roots.push(word(if folder.is_empty() { "/" } else { folder }));
            if name != "*" {
                names.push(word(name));
            }
        } else {
            roots.push(file);
        }
    }
    if roots.is_empty() {
        roots.push(word("."));
    }
    out.extend(roots);
    if !recursive {
        out.extend(words(&["-maxdepth", if fits { "1" } else { "0" }]));
    }
    if names.len() > 1 {
        out.push(word("("));
    }
    let several = names.len() > 1;
    for (at, name) in names.into_iter().enumerate() {
        if at > 0 {
            out.push(word("-o"));
        }
        out.push(word("-iname"));
        out.push(name);
    }
    if several {
        out.push(word(")"));
    }
    if bound.has("file") {
        out.extend(words(&["-type", "f"]));
    } else if bound.has("directory") {
        out.extend(words(&["-type", "d"]));
    }
    out
}

fn deletes(bound: &Bound, files: Vec<Arg>, handed: bool, recursive: bool) -> Vec<Arg> {
    let names = bound.values("include").iter().chain(bound.values("filter"));
    let names: Vec<&Arg> = names.collect();
    // `Remove-Item . -Recurse -Include *.tmp`: of what lies there only that.
    if recursive
        && let [name] = names.as_slice()
        && !files.is_empty()
        && !files.iter().any(|file| file.is_pattern() || by_item(file))
    {
        let mut out = words(&["find"]);
        out.extend(files);
        out.extend([word("-iname"), (*name).clone(), word("-delete")]);
        return out;
    }
    let program: &[&str] = if recursive { &["rm", "-r"] } else { &["rm"] };
    let item = files.iter().any(by_item);
    let mut out = if item {
        words(&["xargs", "-I{}"])
    } else {
        Vec::new()
    };
    out.extend(by_pipe(handed, program));
    out.extend(files.into_iter().map(placed));
    out
}

/// A copy or a move of `files` to `to`.
fn brings(program: &[&str], files: Vec<Arg>, handed: bool, to: Vec<Arg>) -> Vec<Arg> {
    let item = files.iter().chain(&to).any(by_item);
    let mut out = if handed || item {
        words(&["xargs", "-I{}"])
    } else {
        Vec::new()
    };
    out.extend(words(program));
    if handed {
        out.push(word("{}"));
    }
    out.extend(files.into_iter().map(placed));
    out.extend(to.into_iter().map(placed));
    out
}

/// `New-Item`: a folder, a link, a file — written anew where it is told to by force.
fn makes(does: Does, bound: &Bound, files: Vec<Arg>) -> Vec<Arg> {
    let name = bound.files(&["name"]).pop();
    let mut places: Vec<Arg> = files;
    if let Some(name) = name {
        if places.is_empty() {
            places.push(name);
        } else {
            for place in &mut places {
                place.text = format!("{}/{}", place.text, name.text);
                place.unknown |= name.unknown;
                place.expands |= name.expands;
            }
        }
    }
    let kind = bound.values("itemtype").first();
    let kind = kind
        .map(|kind| kind.text.to_lowercase())
        .unwrap_or_default();
    let mut out = match kind.as_str() {
        _ if does == Does::MakesFolder => words(&["mkdir", "-p"]),
        "directory" | "container" => words(&["mkdir", "-p"]),
        "symboliclink" | "junction" | "hardlink" => {
            let mut out = words(if kind == "hardlink" {
                &["ln", "-f"]
            } else {
                &["ln", "-s", "-f"]
            });
            out.extend(bound.files(&["value"]));
            out
        }
        _ if bound.has("force") => words(&["tee"]),
        _ => words(&["touch"]),
    };
    out.extend(places);
    out
}

/// What it loads, and into which file.
fn fetches(args: &[Arg]) -> Vec<Arg> {
    let mut out = words(&["curl"]);
    let into = args.iter().position(|arg| {
        arg.parameter && arg.text.len() > 4 && "-outfile".starts_with(&arg.text.to_lowercase())
    });
    if let Some(at) = into {
        let file = args[at].value.as_deref().or(args.get(at + 1));
        out.push(word("-o"));
        out.push(file.map_or_else(Arg::hidden, slashed));
    }
    out
}

/// A block it runs stands among the commands already; what it runs elsewhere does not.
fn runs_block(first: &Arg, args: &[Arg]) -> Meaning {
    let name = plain_name(&first.text);
    let begins = |names: &[&str]| {
        args.iter().any(|arg| {
            arg.parameter
                && arg.text.len() > 2
                && names
                    .iter()
                    .any(|name| name.starts_with(&arg.text.to_lowercase()))
        })
    };
    let elsewhere = begins(&[
        "-computername",
        "-hostname",
        "-session",
        "-vmname",
        "-containerid",
    ]) || args
        .iter()
        .any(|arg| arg.parameter && arg.text.eq_ignore_ascii_case("-cn"));
    let by_file = begins(&["-filepath"]);
    let shows = args.iter().any(|arg| arg.text.starts_with('{'));
    Meaning {
        words: words(if elsewhere { &["ssh"] } else { &["echo"] }),
        why: if name.contains("job") {
            Some(JOB)
        } else if elsewhere || by_file || !shows {
            Some(RUNS_TEXT)
        } else {
            None
        },
        suspect: (elsewhere || by_file || !shows).then(|| Some(texts(args))),
        words_matter: true,
        ..Meaning::default()
    }
}

/// `Start-Process`: the program it starts, with its words — as another user where it asks for more rights.
fn starts(bound: &mut Bound) -> Meaning {
    let Some(program) = bound.values("filepath").first().cloned() else {
        return Meaning {
            why: Some(STARTS),
            suspect: Some(None),
            ..Meaning::default()
        };
    };
    let args: Vec<Arg> = bound
        .values("argumentlist")
        .iter()
        .flat_map(|arg| {
            let split = arg.text.split_whitespace();
            split
                .map(|text| Arg {
                    text: text.trim_matches('"').to_owned(),
                    ..arg.clone()
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let mut meaning = of_program(&program, &args);
    meaning.why = Some(STARTS);
    let raised = bound
        .values("verb")
        .iter()
        .any(|verb| verb.unknown || verb.text.to_lowercase().starts_with("runas"));
    if raised {
        meaning.words.insert(0, word("sudo"));
    }
    meaning
}

/// A program, by its plain name: Windows' own in the words of a POSIX system, a shell with what it runs.
fn of_program(first: &Arg, args: &[Arg]) -> Meaning {
    let name = program_name(&first.text);
    // One named by its path stays so: it may be any program of that name.
    let whole = first.text.replace('\\', "/");
    let folder = whole.rfind('/').map_or("", |at| &whole[..=at]);
    let mut out = vec![Arg {
        text: format!("{folder}{name}"),
        ..first.clone()
    }];
    out.extend(args.iter().map(|arg| {
        match &arg.value {
            Some(value) => Arg {
                text: format!("{}:{}", arg.text, value.text),
                unknown: arg.unknown || value.unknown,
                expands: arg.expands || value.expands,
                exact: true,
                ..Arg::default()
            },
            // Windows hands a program its words as they are, whatever `*` they hold.
            None => Arg {
                exact: true,
                ..arg.clone()
            },
        }
    }));
    let mut meaning = Meaning {
        words_matter: true,
        ..Meaning::default()
    };
    let option = |arg: &Arg, long: &str, least: usize| {
        let text = arg.text.to_lowercase();
        let text = text.trim_start_matches(['-', '/']);
        arg.text.starts_with(['-', '/']) && text.len() >= least && long.starts_with(text)
    };
    match name.as_str() {
        "powershell" | "pwsh" => {
            meaning.why = Some(RUNS_TEXT);
            let at = args.iter().position(|arg| option(arg, "command", 1));
            let by_file = args.iter().any(|arg| option(arg, "file", 1));
            let encoded = args.iter().any(|arg| {
                option(arg, "encodedcommand", 1) || arg.text.eq_ignore_ascii_case("-ec")
            });
            let given = match at {
                Some(at) => &args[at + 1..],
                // Windows' own takes what is no option for its command.
                None => args,
            };
            if encoded || given.is_empty() || given.iter().any(|arg| arg.unknown) {
                meaning.suspect = Some(None);
            } else if by_file && at.is_none() {
                meaning.suspect = Some(Some(String::new()));
            } else if at.is_some() {
                // A block handed over so stands among the commands already.
                meaning.nested = (!given.iter().any(|arg| arg.text.starts_with('{')))
                    .then(|| (Language::PowerShell, texts(given)));
            } else {
                meaning.suspect = Some(Some(texts(given)));
            }
        }
        "cmd" => {
            meaning.why = Some(RUNS_TEXT);
            let at = args.iter().position(|arg| {
                let text = arg.text.to_lowercase();
                text.starts_with("/c") || text.starts_with("/k") || text.starts_with("/r")
            });
            match at {
                Some(at) if !args[at..].iter().any(|arg| arg.unknown) => {
                    let glued = args[at].text.get(2..).unwrap_or_default();
                    let text = format!("{glued} {}", texts(&args[at + 1..]));
                    meaning.nested = Some((Language::Cmd, text));
                }
                _ => meaning.suspect = Some(None),
            }
        }
        "bash" | "sh" | "zsh" | "wsl" => {
            meaning.why = Some(RUNS_TEXT);
            let at = args.iter().position(|arg| {
                let letters = arg.text.strip_prefix('-').unwrap_or_default();
                letters.ends_with('c') && letters.chars().all(|c| c.is_ascii_lowercase())
            });
            match at.and_then(|at| args.get(at + 1)) {
                Some(text) if !text.unknown => {
                    meaning.nested = Some((Language::Posix, text.text.clone()));
                }
                Some(_) => meaning.suspect = Some(None),
                None if name == "wsl" => meaning.nested = Some((Language::Posix, texts(args))),
                None => meaning.suspect = Some(Some(String::new())),
            }
        }
        _ => {}
    }
    meaning.words = match of_windows(&name, &out[1..]) {
        Some(mut words) => {
            words[0].text.insert_str(0, folder);
            words
        }
        None => out,
    };
    meaning
}

/// A program's name without its folder and its ending, in small letters.
fn program_name(path: &str) -> String {
    let name = base(path.rsplit('\\').next().unwrap_or(path)).to_lowercase();
    [".exe", ".cmd", ".bat", ".com", ".ps1"]
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .map_or(name.clone(), str::to_owned)
}

/// Windows' own programs that take or bring files, and those that only look.
fn of_windows(name: &str, args: &[Arg]) -> Option<Vec<Arg>> {
    // Git brings programs of the same names with other options.
    let of_git = args.iter().any(|arg| arg.text.starts_with('-'));
    let option = |of: &str| args.iter().any(|arg| arg.text.eq_ignore_ascii_case(of));
    let named = || {
        args.iter()
            .filter(|arg| !arg.text.starts_with('/'))
            .map(slashed)
    };
    let with = |program: &[&str]| {
        let mut out = words(program);
        out.extend(named());
        Some(out)
    };
    match name {
        "robocopy" => {
            let moves = option("/mov") || option("/move");
            let empties = option("/mir") || option("/purge");
            let mut out = words(match (empties, moves) {
                (true, _) => &["rsync", "-r", "--delete"],
                (_, true) => &["mv"],
                _ => &["cp", "-r"],
            });
            out.extend(named().take(2));
            Some(out)
        }
        "xcopy" => with(&["cp", "-r"]),
        "curl" | "wget"
            if args
                .iter()
                .any(|arg| arg.text.to_lowercase().starts_with("-outf")) =>
        {
            Some(fetches(args))
        }
        "sort" if option("/o") => Some(
            words(&["tee"])
                .into_iter()
                .chain(named().next_back())
                .collect(),
        ),
        "find" | "more" | "where" | "comp" | "fc" | "tree" | "hostname" if of_git => None,
        "findstr" | "find" => {
            let mut out = words(&["grep"]);
            out.extend(named().skip(1));
            Some(out)
        }
        "where" => with(&["which"]),
        "more" => with(&["cat"]),
        "fc" | "comp" => with(&["diff"]),
        "tree" => with(&["ls"]),
        "hostname" | "systeminfo" | "tasklist" if args.is_empty() => Some(words(&["echo"])),
        "taskkill" => Some(words(&["pkill"])),
        "attrib" | "icacls" => with(&["chmod"]),
        "takeown" => with(&["chown"]),
        // What it looks for is no path, though it may read like one (`\bname\b`).
        "rg" | "grep" => {
            let mut out = words(&[name]);
            out.extend(behind_pattern(args));
            Some(out)
        }
        "git" if args.first().is_some_and(|sub| sub.text == "grep") => {
            let mut out = words(&["git", "grep"]);
            out.extend(behind_pattern(&args[1..]));
            Some(out)
        }
        _ => None,
    }
}

/// `args` with nothing said of the first that is no option: what a search looks for.
fn behind_pattern(args: &[Arg]) -> Vec<Arg> {
    let pattern = args.iter().position(|arg| !arg.text.starts_with('-'));
    let mut out = args.to_vec();
    if let Some(at) = pattern {
        let looks_like_a_path = out[at].text.starts_with('\\') || names_a_drive(&out[at].text);
        if looks_like_a_path && !out[at].expands {
            out[at] = word(".");
        }
    }
    out
}

/// The commands of a text for `cmd`, joined by `&`, `&&`, `|` and `||`.
pub(super) fn of_cmd(text: &str) -> Vec<Call> {
    let mut calls = Vec::new();
    let mut call = Call::default();
    let mut word_at_hand = Arg::default();
    let (mut started, mut quoted, mut over) = (false, false, None::<bool>);
    let mut chars = text.trim().chars().peekable();
    let end_word =
        |word: &mut Arg, started: &mut bool, over: &mut Option<bool>, call: &mut Call| {
            if !std::mem::take(started) {
                return;
            }
            let word = std::mem::take(word);
            match over.take() {
                Some(_) if word.text.eq_ignore_ascii_case("nul") => {}
                Some(adds) => call.over.push((slashed(&word), adds)),
                None => call.words.push(word),
            }
        };
    let mut end = |call: &mut Call| {
        let mut done = std::mem::take(call);
        if !done.words.is_empty() || !done.over.is_empty() {
            done.means = means_in_cmd(&done.words);
            calls.push(done);
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '%' => {
                started = true;
                word_at_hand.text.push('$');
                word_at_hand.expands = true;
                word_at_hand.unknown = true;
                while chars.next_if(|c| *c != '%' && !c.is_whitespace()).is_some() {}
                chars.next_if_eq(&'%');
            }
            c if quoted => word_at_hand.text.push(c),
            '^' => word_at_hand.text.extend(chars.next()),
            '&' | '|' | '\n' | '(' | ')' => {
                // `2>&1`.
                if c == '&' && over.is_some() && !started {
                    chars.next();
                    over = None;
                    continue;
                }
                end_word(&mut word_at_hand, &mut started, &mut over, &mut call);
                end(&mut call);
            }
            '>' => {
                if word_at_hand.text.chars().all(|c| c.is_ascii_digit()) {
                    word_at_hand = Arg::default();
                    started = false;
                }
                end_word(&mut word_at_hand, &mut started, &mut over, &mut call);
                over = Some(chars.next_if_eq(&'>').is_some());
            }
            c if c.is_whitespace() || matches!(c, ',' | ';') => {
                end_word(&mut word_at_hand, &mut started, &mut over, &mut call);
            }
            c => {
                started = true;
                word_at_hand.text.push(c);
            }
        }
    }
    end_word(&mut word_at_hand, &mut started, &mut over, &mut call);
    end(&mut call);
    calls
}

/// One command of `cmd`'s in the words of a POSIX system.
fn means_in_cmd(all: &[Arg]) -> Vec<Arg> {
    let Some((first, args)) = all.split_first() else {
        return Vec::new();
    };
    let name = program_name(first.text.trim_start_matches('@'));
    // Its options may be glued to each other and to the name (`rd/s/q`).
    let (name, glued) = name
        .split_once('/')
        .map_or((name.as_str(), ""), |(name, rest)| (name, rest));
    let option = |letter: &str| {
        glued.split('/').any(|of| of == letter)
            || args.iter().any(|arg| {
                let lower = arg.text.to_lowercase();
                lower.starts_with('/') && lower[1..].split('/').any(|of| of == letter)
            })
    };
    let files = || {
        args.iter()
            .filter(|arg| !arg.text.starts_with('/'))
            .map(slashed)
    };
    let with = |program: &[&str]| {
        let mut out = words(program);
        out.extend(files());
        out
    };
    match name {
        "del" | "erase" | "rd" | "rmdir" => with(if option("s") { &["rm", "-r"] } else { &["rm"] }),
        "copy" => with(&["cp"]),
        "move" | "ren" | "rename" => with(&["mv"]),
        "type" => with(&["cat"]),
        "dir" => with(&["ls"]),
        "cd" | "chdir" | "pushd" => with(&["cd"]),
        "md" | "mkdir" => with(&["mkdir", "-p"]),
        "echo" | "rem" | "set" | "ver" | "cls" | "exit" => words(&["echo"]),
        // The program behind them.
        "call" | "start" | "for" | "if" if !args.is_empty() => {
            let at = args
                .iter()
                .position(|arg| arg.text.eq_ignore_ascii_case("do"))
                .map_or(0, |at| at + 1);
            let behind: Vec<Arg> = args[at..]
                .iter()
                .skip_while(|arg| arg.text.starts_with('/'))
                .cloned()
                .collect();
            means_in_cmd(&behind)
        }
        _ => of_program(first, args).words,
    }
}

//! What a cmdlet means in the words of a POSIX system, which the rest of the gate reads: `Remove-Item -Recurse build`
//! is `rm -r build`, `Get-ChildItem -Filter *.log` a `find . -maxdepth 1 -name *.log`.
//!
//! Not a translation to run: only what the gate asks about counts — which files a command reads, writes over or takes,
//! and whether what it does reaches past the folder. A parameter is bound as PowerShell does, by its name, one of its
//! short names or the beginning of one; where that fails every word counts as a file, so what is not known is asked
//! about rather than let through.

use super::{
    Arg, CALLS, Call, JOB, Language, OF_TEXTS, REDEFINES, RUNS_TEXT, SETS, STARTS, Script,
    UNREADABLE, Whence,
};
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
    /// It goes to a drive that holds no files.
    pub adrift: bool,
    /// Files it writes beside what its words do: a program's output, what a variable's name leads to.
    pub over: Vec<(Arg, bool)>,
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
    /// Runs a block, or calls a method, with each of what it reads.
    Each,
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

/// The parameters every cmdlet has: one a cmdlet has of its own goes before them where it is shortened.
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
        &["where-object", "where", "?"],
        "filterscript= property= value= inputobject= eq|ieq ceq ne|ine cne gt|igt cgt lt|ilt clt ge|ige cge le|ile cle \
         like|ilike clike notlike|inotlike cnotlike match|imatch cmatch notmatch|inotmatch cnotmatch \
         contains|icontains ccontains notcontains|inotcontains cnotcontains in|iin cin notin|inotin cnotin is isnot \
         not",
        &[],
        Does::Passes,
    ),
    cmdlet(
        &["select-object", "select"],
        "inputobject= property= excludeproperty= expandproperty= unique caseinsensitive last= first= skip= skiplast= \
         wait index= skipindex=",
        &["property"],
        Does::Passes,
    ),
    cmdlet(
        &["sort-object", "sort"],
        "property= descending unique top= bottom= stable inputobject= culture= casesensitive",
        &[],
        Does::Passes,
    ),
    cmdlet(
        &["get-unique", "gu"],
        "inputobject= asstring ontype caseinsensitive",
        &[],
        Does::Passes,
    ),
    cmdlet(
        &["foreach-object", "foreach", "%"],
        "inputobject= begin= process= end= remainingscripts= membername= argumentlist|args= parallel= throttlelimit= \
         timeoutseconds= asjob usenewrunspace",
        &["process", "argumentlist", "end"],
        Does::Each,
    ),
    cmdlet(
        &["write-output", "echo", "write"],
        "inputobject= noenumerate",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["write-host"],
        "object|msg|message= nonewline separator= foregroundcolor= backgroundcolor=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["write-error"],
        "message|msg= exception= errorrecord= category= errorid= targetobject= recommendedaction= \
         categoryactivity|activity= categoryreason|reason= categorytargetname|targetname= \
         categorytargettype|targettype=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &[
            "write-warning",
            "write-verbose",
            "write-debug",
            "write-information",
        ],
        "message|msg|messagedata= tags=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["write-progress"],
        "activity= status= id= percentcomplete= secondsremaining= currentoperation= parentid= completed sourceid=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &[
            "out-string",
            "oss",
            "out-host",
            "oh",
            "out-null",
            "out-default",
        ],
        "inputobject= stream width= nonewline paging transcript",
        &[],
        Does::Says,
    ),
    cmdlet(
        &[
            "format-table",
            "ft",
            "format-list",
            "fl",
            "format-wide",
            "fw",
            "format-custom",
            "fc",
        ],
        "property= groupby= view= showerror displayerror force expand= inputobject= autosize hidetableheaders wrap \
         repeatheader column= depth= excludeproperty=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["measure-object", "measure"],
        "property= inputobject= standarddeviation sum allstats average maximum minimum line word character \
         ignorewhitespace",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["group-object", "group"],
        "property= noelement ashashtable|aht asstring inputobject= culture= casesensitive",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["compare-object", "compare", "diff"],
        "referenceobject= differenceobject= syncwindow= property= excludedifferent includeequal passthru culture= \
         casesensitive",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["convertto-json", "convertfrom-json"],
        "inputobject= depth= compress enumsasstrings asarray escapehandling= ashashtable noenumerate datekind=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["convertto-csv", "convertfrom-csv", "convertfrom-stringdata"],
        "inputobject= delimiter= useculture|uc includetypeinformation|iti notypeinformation|nti quotefields|qf= \
         usequotes|uq= noheader header= stringdata=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["convertto-html", "convertto-xml"],
        "inputobject= property= body= head= title= as= cssuri|uri= postcontent= precontent= meta= charset= \
         transitional fragment notypeinformation depth=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["join-string"],
        "property= separator= outputprefix|op= outputsuffix|os= singlequote doublequote formatstring= useculture \
         inputobject=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-date", "date"],
        "date|lastwritetime= unixtimeseconds|unixtime= year= month= day= hour= minute= second= millisecond= \
         displayhint= uformat= format= asutc",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-location", "gl", "pwd"],
        "psprovider= psdrive= stack stackname=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-member", "gm"],
        "inputobject= name= membertype|type= view= static force",
        &[],
        Does::Says,
    ),
    // `-ArgumentList` is left out: it has a provider look for what it is given.
    cmdlet(
        &["get-command", "gcm"],
        "name= verb= noun= module|pssnapin= fullyqualifiedmodule= commandtype|type= totalcount= syntax showcommandinfo \
         all listimported parametername= parametertype= usefuzzymatching fuzzyminimumdistance= \
         useabbreviationexpansion",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-module", "gmo"],
        "name= fullyqualifiedname= all listavailable psedition= skipeditioncheck refresh pssession= cimsession= \
         cimresourceuri= cimnamespace=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-process", "gps", "ps"],
        "name|processname= id|pid= inputobject= includeusername module fileversioninfo|fv|fvi computername|cn=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-service", "gsv"],
        "name|servicename= dependentservices|ds requiredservices|sdo|servicesdependedon displayname= include= \
         exclude= inputobject= computername|cn=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-random"],
        "setseed= maximum= minimum= inputobject= count= shuffle",
        &[],
        Does::Says,
    ),
    cmdlet(
        &[
            "get-host",
            "get-uiculture",
            "clear-host",
            "clear",
            "cls",
            "get-uptime",
        ],
        "since",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-culture"],
        "name= nouseroverrides listavailable",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-timezone", "gtz"],
        "id= name= listavailable",
        &[],
        Does::Says,
    ),
    cmdlet(&["get-computerinfo", "gin"], "property=", &[], Does::Says),
    cmdlet(&["get-verb"], "verb= group=", &[], Does::Says),
    cmdlet(&["get-executionpolicy"], "scope= list", &[], Does::Says),
    cmdlet(
        &["get-history", "ghy", "h", "history"],
        "id= count=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-alias", "gal"],
        "name= exclude= scope= definition=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-psdrive", "gdr"],
        "name= literalname= scope= psprovider=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["get-job", "gjb"],
        "id= name= instanceid= state= command= filter= hasmoredata= before= after= newest= includechildjob \
         childjobstate=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["split-path"],
        "path= literalpath|pspath|lp= parent leaf leafbase extension qualifier noqualifier resolve isabsolute \
         credential=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["join-path"],
        "path|pspath= childpath= additionalchildpath= resolve credential=",
        &[],
        Does::Says,
    ),
    cmdlet(
        &["new-timespan"],
        "start|lastwritetime= end= days= hours= minutes= seconds= milliseconds=",
        &[],
        Does::Says,
    ),
    cmdlet(&["new-guid"], "empty inputobject=", &[], Does::Says),
    cmdlet(
        &["start-sleep", "sleep"],
        "seconds= milliseconds|ms= duration|ts=",
        &[],
        Does::Says,
    ),
    cmdlet(&["set-strictmode"], "version|v= off", &[], Does::Says),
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
        "filepath|path|pspath= argumentlist|args= credential|runas= workingdirectory= loaduserprofile|lup \
         nonewwindow|nnw passthru redirectstandarderror|rse= redirectstandardinput|rsi= redirectstandardoutput|rso= \
         verb= windowstyle= wait usenewenvironment environment=",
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
        &["invoke-command", "icm"],
        "scriptblock|command= argumentlist|args= inputobject= nonewscope session= computername|cn= credential= port= \
         usessl configurationname= applicationname= throttlelimit= connectionuri|uri|cu= asjob \
         indisconnectedsession|disconnected sessionname= hidecomputername|hcn jobname= filepath|pspath= \
         allowredirection sessionoption= authentication= enablenetworkaccess runasadministrator vmid|vmguid= vmname= \
         containerid= certificatethumbprint= hostname= username= keyfilepath|identityfilepath= subsystem= \
         connectingtimeout= sshtransport sshconnection= remotedebug options=",
        &["scriptblock"],
        Does::RunsBlock,
    ),
    cmdlet(
        &["measure-command"],
        "expression= inputobject=",
        &["expression"],
        Does::RunsBlock,
    ),
    cmdlet(
        &["start-job", "sajb", "start-threadjob"],
        "scriptblock|command= argumentlist|args= inputobject= name= filepath= literalpath|pspath|lp= definitionname= \
         definitionpath= type= credential= authentication= initializationscript= workingdirectory= runas32 \
         psversion= throttlelimit= streaminghost=",
        &["scriptblock", "initializationscript"],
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
    match lower.split_once('\\') {
        // Any other name in front is a folder's, with a script of the cmdlet's name in it.
        Some((module, name)) if module.starts_with("microsoft.powershell.") => name.to_owned(),
        _ => lower,
    }
}

/// Whether a cmdlet is named with its module: where that has none of this name, it is a folder's and a script in it.
fn with_module(name: &str) -> bool {
    name.contains('\\')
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
    by: By,
}

/// Who a cmdlet has a parameter from, in the order PowerShell looks for one that is shortened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Itself,
    /// Every cmdlet has it.
    All,
    FileSystem,
}

/// The parameters of `cmdlet`, those every cmdlet has among them.
fn parameters(cmdlet: &Cmdlet) -> Vec<Takes> {
    let of = |takes: &'static str, by: By| {
        takes.split_whitespace().map(move |told| {
            let mut names = told.trim_matches(['~', '=']).split('|');
            Takes {
                name: names.next().unwrap_or_default(),
                short: names.collect(),
                valued: told.ends_with('='),
                by: if told.starts_with('~') {
                    By::FileSystem
                } else {
                    by
                },
            }
        })
    };
    of(cmdlet.takes, By::Itself)
        .chain(of(COMMON, By::All))
        .collect()
}

/// Whether `written` may stand for one of them, or for several.
fn names_one(known: &[Takes], written: &str) -> bool {
    let written = written.trim_start_matches('-').to_lowercase();
    known.iter().any(|takes| {
        let mut names = takes.short.iter().chain([&takes.name]);
        names.any(|name| name.starts_with(&written))
    })
}

/// The parameter PowerShell takes `written` for: by its name or a short one, else the only one that begins so.
fn parameter<'a>(known: &'a [Takes], written: &str) -> Option<&'a Takes> {
    let written = written.trim_start_matches('-').to_lowercase();
    let named = |takes: &&Takes| takes.name == written || takes.short.contains(&written.as_str());
    if let Some(named) = known.iter().find(named) {
        return Some(named);
    }
    for by in [By::Itself, By::All, By::FileSystem] {
        let mut begin = known
            .iter()
            .filter(|takes| takes.by == by && takes.name.starts_with(&written));
        if let Some(only) = begin.next() {
            return begin.next().is_none().then_some(only);
        }
    }
    None
}

/// A cmdlet's words by the parameters they fill.
#[derive(Debug, Default)]
struct Bound {
    on: Vec<&'static str>,
    /// Those of [`Self::on`] whose value may turn them off after all (`-WhatIf:$x`, `-WhatIf:0.0`).
    unsure: Vec<&'static str>,
    given: Vec<(&'static str, Vec<Arg>)>,
}

impl Bound {
    /// Whether it may be on: for one that makes a cmdlet do more.
    fn has(&self, name: &str) -> bool {
        self.on.contains(&name)
    }

    /// Whether it is on: for one that makes it do less.
    fn surely(&self, name: &str) -> bool {
        self.has(name) && !self.unsure.contains(&name)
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
        let files = self.values(name).iter().map(path);
        files
            .map(|file| Arg {
                exact: file.exact || exact,
                ..file
            })
            .collect()
    }
}

/// Written alone and without quotes, it ends a cmdlet's parameters: what follows is a value, whatever it begins with.
pub(super) const NO_MORE: &str = "--";

/// A cmdlet's words without a [`NO_MORE`], those behind it as the values they are; and whether it stands where what
/// PowerShell makes of it does not show.
fn without_end(args: &[Arg]) -> (Vec<Arg>, bool) {
    let is_end = |arg: &Arg| arg.parameter && arg.text == NO_MORE;
    let Some(at) = args.iter().position(is_end) else {
        return (args.to_vec(), false);
    };
    let (before, behind) = (&args[..at], &args[at + 1..]);
    // `-Path -- x`, `-- -Path:x`.
    let odd = before
        .last()
        .is_some_and(|arg| arg.listed || arg.parameter && arg.value.is_none())
        || behind.iter().any(|arg| arg.value.is_some());
    let values = behind.iter().map(|arg| Arg {
        parameter: false,
        ..arg.clone()
    });
    (before.iter().cloned().chain(values).collect(), odd)
}

/// `args` as PowerShell binds them to `cmdlet`; `None` where it knows one of them not, and runs nothing.
fn bind(cmdlet: &Cmdlet, args: &[Arg]) -> Option<Bound> {
    let known = parameters(cmdlet);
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
        let takes = parameter(&known, &arg.text)?;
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
                    let next = args.get(at)?;
                    if next.parameter && (next.value.is_some() || names_one(&known, &next.text)) {
                        return None;
                    }
                    // One it does not know is the value itself: `-Path -x`.
                    values = value_at(&mut at);
                    values[0].parameter = false;
                }
            }
            bound.given.push((takes.name, values));
        } else {
            let value = arg.value.as_ref().map(|value| value.text.to_lowercase());
            match value.as_deref() {
                Some("$false") => continue,
                None | Some("$true") => {}
                Some(_) => bound.unsure.push(takes.name),
            }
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

/// A path as a cmdlet takes it, told as a program would be handed it: `FileSystem::src` is `src`. Where one lies on a
/// drive only the shell knows (`Temp:/x`, one of `New-PSDrive`) does not show.
pub(super) fn path(arg: &Arg) -> Arg {
    let mut arg = slashed(arg);
    if arg.unknown {
        return arg;
    }
    if let Some((provider, rest)) = arg.text.split_once("::") {
        let provider = provider.rsplit('/').next().unwrap_or_default();
        if provider.eq_ignore_ascii_case("filesystem") {
            arg.text = rest.to_owned();
        }
    }
    if drive(&arg.text).is_some() {
        return arg;
    }
    let on_a_drive = arg
        .text
        .split_once(':')
        .is_some_and(|(drive, _)| drive.chars().count() > 1 && !drive.contains('/'));
    if on_a_drive {
        arg.text.insert(0, '$');
        arg.expands = true;
        arg.unknown = true;
    }
    if arg.text.len() > 1 && arg.text.starts_with('-') {
        // For a program that would be an option.
        arg.text.insert_str(0, "./");
        arg.parameter = false;
    }
    arg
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
    out.extend(values.iter().map(path));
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
const SYSTEM: &[&str] = &[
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
    "icim",
    "new-ciminstance",
    "ncim",
    "set-ciminstance",
    "scim",
    "remove-ciminstance",
    "rcim",
    "invoke-wmimethod",
    "iwmi",
    "set-wmiinstance",
    "swmi",
    "remove-wmiobject",
    "rwmi",
    "sasv",
    "spsv",
    "set-executionpolicy",
    "set-mppreference",
    "add-mppreference",
    "netsh",
    "new-psdrive",
    "ndr",
    "subst",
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
        &[
            "query",
            "queryex",
            "qc",
            "qdescription",
            "qfailure",
            "qfailureflag",
            "qsidtype",
            "qprivs",
            "qtriggerinfo",
            "qprotection",
            "enumdepend",
            "sdshow",
            "getdisplayname",
            "getkeyname",
        ],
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
        let verb = arg.text.to_lowercase();
        !arg.parameter && (SC_VERBS.contains(&verb.as_str()) || verb.starts_with("\\\\"))
    });
    if first.text.eq_ignore_ascii_case("sc") && of_services {
        return of_program(first, args);
    }
    let (args, odd) = without_end(args);
    let mut meaning = of_cmdlet(cmdlet, first, &args, call, of_files);
    meaning.elsewhere |= odd;
    if with_module(&first.text) {
        meaning.why = meaning.why.or(Some(UNREADABLE));
    }
    meaning
}

/// What `sc` begins with where the program for services is meant, not `Set-Content`.
const SC_VERBS: [&str; 35] = [
    "query",
    "queryex",
    "start",
    "pause",
    "interrogate",
    "continue",
    "stop",
    "config",
    "description",
    "failure",
    "failureflag",
    "sidtype",
    "privs",
    "managedaccount",
    "qc",
    "qdescription",
    "qfailure",
    "qfailureflag",
    "qsidtype",
    "qprivs",
    "qtriggerinfo",
    "qprotection",
    "delete",
    "create",
    "control",
    "sdshow",
    "sdset",
    "showsid",
    "triggerinfo",
    "preferrednode",
    "getdisplayname",
    "getkeyname",
    "enumdepend",
    "boot",
    "lock",
];

fn of_cmdlet(
    cmdlet: &'static Cmdlet,
    first: &Arg,
    args: &[Arg],
    call: &Call,
    of_files: bool,
) -> Meaning {
    let means = |words: Vec<Arg>| Meaning {
        words,
        words_matter: true,
        ..Meaning::default()
    };
    match cmdlet.does {
        Does::Says => return says(cmdlet, first, args, call.piped),
        Does::Each => return each(cmdlet, args, call),
        Does::Passes => return passes(cmdlet, args),
        Does::Fetches => return means(fetches(args)),
        Does::RunsBlock => return runs_block(cmdlet, first, args),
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
    let bound = bound.unwrap_or_else(|| {
        let given = args.iter().filter_map(|arg| match &arg.value {
            Some(value) => Some((**value).clone()),
            None => (!arg.parameter).then(|| arg.clone()),
        });
        Bound {
            on: vec!["recurse", "force"],
            given: vec![(
                cmdlet.places.first().copied().unwrap_or("path"),
                given.collect(),
            )],
            ..Bound::default()
        }
    });
    if bound.surely("whatif") {
        return means(words(&["echo"]));
    }
    // A command that is handed its files through the pipe names none.
    let mut files = bound.files(&["path", "filepath", "literalpath"]);
    if cmdlet.names.contains(&"start-transcript") && files.is_empty() {
        // Under a name of its own there, or else in the owner's folder.
        files = bound.files(&["outputdirectory"]);
        match files.first_mut() {
            Some(folder) => folder.text.push_str("/PowerShell_transcript.txt"),
            None => files.push(Arg::hidden()),
        }
    }
    let handed = files.is_empty() && call.piped;
    // Only the registry has such: a file's own are set, never made.
    const OF_REGISTRY: [&str; 5] = [
        "new-itemproperty",
        "remove-itemproperty",
        "rename-itemproperty",
        "copy-itemproperty",
        "move-itemproperty",
    ];
    let full = cmdlet.full(&first.text).unwrap_or_default();
    let of_drive = |file: &Arg| drive(&file.text).is_some_and(is_registry);
    // Where the text went to such a drive, a name without one is looked for there, from its root too (`\Software`).
    let named_there = |file: &Arg| !names_a_drive(&file.text) && !file.text.starts_with("//");
    let of_registry = files.iter().any(of_drive)
        || OF_REGISTRY.contains(&full)
        || full.ends_with("-itemproperty") && files.iter().any(|file| file.unknown)
        || call.adrift && (files.is_empty() || files.iter().any(named_there));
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
        let elsewhere = args.iter().any(|arg| {
            let text = &arg.value.as_deref().unwrap_or(arg).text;
            let name = text.rsplit([':', '\\', '/']).next().unwrap_or(text);
            points_elsewhere(&name.to_lowercase())
        });
        return Meaning {
            why: Some(if renames { REDEFINES } else { SETS }),
            suspect: (renames && cmdlet.does != Does::Deletes).then(|| Some(texts(args))),
            elsewhere,
            ..means(words(&["echo"]))
        };
    }
    let recursive = bound.has("recurse");
    match cmdlet.does {
        // What it was meant to be given does not show.
        Does::Looks | Does::Searches | Does::Names if !sure => {
            let mut out = words(&["cat"]);
            out.extend(files);
            out.push(Arg::hidden());
            Meaning {
                why: Some(UNREADABLE),
                ..means(out)
            }
        }
        Does::Searches if !of_files && files.is_empty() => means(words(&["cat"])),
        Does::Looks | Does::Searches => {
            let mut out = by_pipe(handed, &["cat"]);
            out.extend(files);
            means(out)
        }
        // Handed files, it hands them on; words are names it looks for.
        Does::Names if handed && of_files => means(words(&["head"])),
        Does::Names | Does::Lists if handed && !of_files => means(words(&["xargs", "ls"])),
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
            if files.is_empty() && (goes == "cd" || handed) {
                out.push(Arg::hidden());
            }
            let adrift = files.iter().any(|file| drive(&file.text).is_some());
            out.extend(files);
            Meaning {
                adrift,
                ..means(out)
            }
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
            let adds = cmdlet.does == Does::Adds || bound.surely("append");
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
        Does::Starts => starts(&bound, args, sure),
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

/// A drive of the shell's own a path begins with (`HKLM:`, `Env:`, `Environment::`), in small letters without its
/// colon; none for a disk's one letter.
fn drive(path: &str) -> Option<&'static str> {
    const DRIVES: [(&str, &str); 14] = [
        ("hklm", "hklm"),
        ("hkcu", "hkcu"),
        ("hkcr", "hkcr"),
        ("hku", "hku"),
        ("hkcc", "hkcc"),
        ("registry", "registry"),
        ("env", "env"),
        ("environment", "env"),
        ("alias", "alias"),
        ("function", "function"),
        ("variable", "variable"),
        ("cert", "cert"),
        ("certificate", "cert"),
        ("wsman", "wsman"),
    ];
    let begins = path.split_once(':')?.0.to_ascii_lowercase();
    // `Microsoft.PowerShell.Core\Registry::…`: the module it comes from.
    let begins = match begins.split_once(['/', '\\']) {
        Some((module, provider)) if module.starts_with("microsoft.") => provider,
        _ => &begins,
    };
    let known = DRIVES.iter().find(|(name, _)| *name == begins);
    known.map(|(_, drive)| *drive)
}

fn is_registry(drive: &str) -> bool {
    !matches!(drive, "env" | "alias" | "function" | "variable")
}

/// Every parameter `args` name of `cmdlet`, with what each is given; `None` where one of them is not known.
fn told<'a>(cmdlet: &Cmdlet, args: &'a [Arg]) -> Option<Vec<(&'static str, Option<&'a Arg>)>> {
    let known = parameters(cmdlet);
    let mut told = Vec::new();
    for (at, arg) in args.iter().enumerate().filter(|(_, arg)| arg.parameter) {
        let takes = parameter(&known, &arg.text)?;
        let next = args
            .get(at + 1)
            .filter(|next| takes.valued && !next.parameter);
        told.push((takes.name, arg.value.as_deref().or(next)));
    }
    Some(told)
}

/// The variables a cmdlet keeps something in by a parameter (`-OutVariable x`): what they held before shows no more,
/// and one that names a drive (`c:notes.txt`) is a file it writes.
pub(super) fn keeps(call: &Call) -> Vec<Arg> {
    let Some((first, args)) = call.words.split_first() else {
        return Vec::new();
    };
    let Some(cmdlet) = known(&first.text) else {
        return Vec::new();
    };
    let known = parameters(cmdlet);
    let named = |arg: &Arg| {
        parameter(&known, &arg.text).is_some_and(|takes| takes.name.ends_with("variable"))
    };
    let names = args
        .iter()
        .enumerate()
        .filter(|(_, arg)| arg.parameter && named(arg));
    names
        .filter_map(|(at, arg)| arg.value.as_deref().or(args.get(at + 1)).cloned())
        .collect()
}

/// One that says something, whatever its words: but for those that ask another computer, or look for a file.
fn says(cmdlet: &Cmdlet, first: &Arg, args: &[Arg], piped: bool) -> Meaning {
    let says = |words: Vec<Arg>, why: Option<&'static str>| Meaning {
        words,
        why,
        ..Meaning::default()
    };
    let Some(told) = told(cmdlet, args) else {
        return says(words(&["echo"]), Some(UNREADABLE));
    };
    let given = |names: &[&str]| told.iter().any(|(name, _)| names.contains(name));
    if given(&["computername", "cimsession", "pssession"]) {
        return says(words(&["ssh"]), None);
    }
    if given(&["resolve"]) {
        return says([words(&["cat"]), vec![Arg::hidden()]].concat(), None);
    }
    // Names, files and even another computer: what it is handed may say any of them.
    const LOOKS_FOR: [&str; 4] = ["get-command", "get-module", "get-process", "get-service"];
    if piped
        && cmdlet
            .full(&first.text)
            .is_some_and(|name| LOOKS_FOR.contains(&name))
    {
        return says(words(&["xargs", "cat"]), None);
    }
    // `Get-Command C:\x`: looked for there, not among the commands.
    if let Some("get-command" | "get-module") = cmdlet.full(&first.text) {
        let named = args.iter().filter_map(|arg| match &arg.value {
            Some(value) => Some(&**value),
            None => (!arg.parameter).then_some(arg),
        });
        let mut places = named
            .filter(|arg| arg.unknown || arg.text.contains(['/', '\\', ':']))
            .map(path)
            .peekable();
        if places.peek().is_some() {
            return says(words(&["cat"]).into_iter().chain(places).collect(), None);
        }
    }
    says(words(&["echo"]), None)
}

/// What `ForEach-Object Name` may name that only answers something; any other name may be a method that changes what it
/// is called on (`Delete`, `CreateText`, `CopyTo`).
const PROPERTIES: [&str; 44] = [
    "name",
    "fullname",
    "basename",
    "extension",
    "length",
    "directory",
    "directoryname",
    "parent",
    "root",
    "exists",
    "mode",
    "attributes",
    "isreadonly",
    "creationtime",
    "creationtimeutc",
    "lastaccesstime",
    "lastaccesstimeutc",
    "lastwritetime",
    "lastwritetimeutc",
    "versioninfo",
    "linktype",
    "target",
    "path",
    "pspath",
    "psparentpath",
    "pschildname",
    "psiscontainer",
    "filename",
    "line",
    "linenumber",
    "matches",
    "groups",
    "captures",
    "value",
    "values",
    "key",
    "keys",
    "count",
    "id",
    "processname",
    "version",
    "source",
    "definition",
    "displayname",
];

/// `ForEach-Object`: the blocks it runs stand among the commands already; a name in their place is a property's, or a
/// method's it calls on each.
fn each(cmdlet: &Cmdlet, args: &[Arg], call: &Call) -> Meaning {
    let is_block = |arg: &Arg| arg.text.starts_with('{') && !arg.unknown;
    let bound = bind(cmdlet, args);
    let harmless = bound.as_ref().is_some_and(|bound| {
        let mut member = bound.values("membername").iter();
        let mut others = ["begin", "process", "end", "remainingscripts", "parallel"]
            .iter()
            .flat_map(|name| bound.values(name))
            .filter(|arg| !is_block(arg));
        let Some(member) = member.next().or_else(|| others.next()) else {
            // Blocks alone: what is handed to them besides is none.
            return bound.values("argumentlist").iter().all(is_block);
        };
        let name = member.text.to_lowercase();
        !member.unknown
            && others.next().is_none()
            && (OF_TEXTS.contains(&name.as_str())
                || PROPERTIES.contains(&name.as_str()) && bound.values("argumentlist").is_empty())
    });
    let beside = bound.as_ref().is_some_and(|bound| bound.has("asjob"));
    if harmless {
        return Meaning {
            words: words(&["echo"]),
            why: beside.then_some(JOB),
            ..Meaning::default()
        };
    }
    let mut takes = by_pipe(call.piped, &["rm", "-r"]);
    if !call.piped {
        let on = bound
            .map(|bound| bound.files(&["inputobject"]))
            .unwrap_or_default();
        let hidden = on.is_empty().then(Arg::hidden);
        takes.extend(on.into_iter().chain(hidden));
    }
    Meaning {
        words: takes,
        why: Some(CALLS),
        ..Meaning::default()
    }
}

/// One that hands on what it reads: `head`, as long as it hands on the files themselves.
fn passes(cmdlet: &Cmdlet, args: &[Arg]) -> Meaning {
    let expands = args.iter().position(|arg| {
        arg.parameter
            && arg.text.len() > 3
            && "-expandproperty".starts_with(&arg.text.to_lowercase())
    });
    let property = expands.and_then(|at| args[at].value.as_deref().or(args.get(at + 1)));
    // `@{n='PSPath'; e={'x'}}`: what it hands on goes by the name of another file.
    let made = cmdlet.names.contains(&"select-object")
        && bind(cmdlet, args).is_none_or(|bound| {
            !bound.values("inputobject").is_empty()
                || bound.values("property").iter().any(|name| name.unknown)
        });
    let whole =
        !made && property.is_none_or(|property| property.text.eq_ignore_ascii_case("fullname"));
    Meaning {
        words: words(if whole { &["head"] } else { &["cut"] }),
        why: told(cmdlet, args).is_none().then_some(UNREADABLE),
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
    if bound.surely("file") {
        out.extend(words(&["-type", "f"]));
    } else if bound.surely("directory") {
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
    // The beginning of a kind is enough, and a pattern counts: the first that fits. What fits none may be a link.
    const KINDS: [&str; 6] = [
        "directory",
        "container",
        "file",
        "symboliclink",
        "junction",
        "hardlink",
    ];
    let kind = bound.values("itemtype").first().map(|kind| {
        let text = kind.text.to_lowercase();
        let fits = KINDS.iter().find(|known| known.starts_with(&text));
        fits.filter(|_| !kind.unknown)
            .copied()
            .unwrap_or("symboliclink")
    });
    let mut out = match kind.unwrap_or("file") {
        _ if does == Does::MakesFolder => words(&["mkdir", "-p"]),
        "directory" | "container" => words(&["mkdir", "-p"]),
        kind @ ("symboliclink" | "junction" | "hardlink") => {
            let mut out = words(if kind == "hardlink" {
                &["ln", "-f"]
            } else {
                &["ln", "-s", "-f"]
            });
            let to = bound.files(&["value"]);
            let hidden = to.is_empty().then(Arg::hidden);
            out.extend(to.into_iter().chain(hidden));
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
        arg.parameter && arg.text.len() > 1 && "-outfile".starts_with(&arg.text.to_lowercase())
    });
    if let Some(at) = into {
        let file = args[at].value.as_deref().or(args.get(at + 1));
        out.push(word("-o"));
        out.push(file.map_or_else(Arg::hidden, path));
    }
    out
}

/// A block it runs stands among the commands already; what it runs elsewhere does not.
fn runs_block(cmdlet: &Cmdlet, first: &Arg, args: &[Arg]) -> Meaning {
    const HERE: [&str; 5] = [
        "scriptblock",
        "argumentlist",
        "inputobject",
        "nonewscope",
        "expression",
    ];
    let name = cmdlet.full(&first.text).unwrap_or_default();
    let bound = bind(cmdlet, args);
    let block = |arg: &Arg| arg.text.starts_with('{') && !arg.unknown;
    let shows = bound.as_ref().is_some_and(|bound| {
        let blocks = ["scriptblock", "expression", "initializationscript"];
        let mut blocks = blocks.iter().flat_map(|name| bound.values(name)).peekable();
        blocks.peek().is_some() && blocks.all(block)
    });
    let of_another = |bound: &Bound| {
        let own = parameters(cmdlet);
        let own = |name: &str| own.iter().any(|of| of.name == name && of.by == By::Itself);
        let given = bound.given.iter().map(|(name, _)| name);
        let mut named = given.chain(&bound.on);
        named.any(|name| own(name) && !HERE.contains(name))
    };
    // Any way to name another computer: by a parameter, or by a word before the block.
    let elsewhere = name == "invoke-command" && bound.as_ref().is_none_or(of_another);
    let hides = elsewhere || !shows;
    Meaning {
        words: words(if elsewhere { &["ssh"] } else { &["echo"] }),
        why: if name.ends_with("job") {
            Some(JOB)
        } else {
            hides.then_some(RUNS_TEXT)
        },
        suspect: hides.then(|| Some(texts(args))),
        words_matter: true,
        ..Meaning::default()
    }
}

/// `Start-Process`: the program it starts, with its words — as another user where it asks for more rights.
fn starts(bound: &Bound, args: &[Arg], sure: bool) -> Meaning {
    let Some(program) = bound.values("filepath").first().filter(|_| sure).cloned() else {
        return Meaning {
            words: args.to_vec(),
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
    if raised || !bound.values("credential").is_empty() {
        meaning.words.insert(0, word("sudo"));
    }
    let into = ["redirectstandardoutput", "redirectstandarderror"];
    let into = into.iter().flat_map(|name| bound.values(name));
    meaning.over = into.map(|file| (path(file), false)).collect();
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
        // It hands the command to `cmd`, for each file it finds; `@path` is that file.
        "forfiles" => {
            meaning.why = Some(RUNS_TEXT);
            let at = args.iter().position(|arg| option(arg, "c", 1));
            match at.and_then(|at| args.get(at + 1)) {
                Some(text) if !text.unknown => {
                    meaning.nested = Some((Language::Cmd, text.text.replace('@', "%@%")));
                }
                Some(_) => meaning.suspect = Some(None),
                None => {}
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
    // `//server/share` is no option.
    let named = || {
        args.iter()
            .filter(|arg| !arg.text.starts_with('/') || arg.text.starts_with("//"))
            .map(slashed)
    };
    // `/O`, `/OUT`, `/OUTPUT`: whatever begins so names the file `sort` writes.
    let into = |arg: &Arg| {
        let text = arg.text.to_lowercase();
        text.starts_with("/o") || text.starts_with("-o")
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
        "sort" if args.iter().any(into) => {
            let mut out = words(&["tee"]);
            for (at, arg) in args.iter().enumerate().filter(|(_, arg)| into(arg)) {
                let stuck = arg.text.split_once(':').map(|(_, file)| Arg {
                    text: file.to_owned(),
                    ..arg.clone()
                });
                let file = stuck.or_else(|| args.get(at + 1).cloned());
                out.push(file.as_ref().map_or_else(Arg::hidden, slashed));
            }
            Some(out)
        }
        // Windows' own unpacks files; Git's turns tabs into blanks.
        "expand" if args.iter().any(|arg| !arg.text.starts_with('-')) => with(&["tee"]),
        "find" | "more" | "where" | "comp" | "fc" | "tree" | "hostname" if of_git => None,
        "findstr" => Some(findstr(args)),
        "find" => {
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

/// `findstr` as a `grep`: the first word is what it looks for, unless an option says it (`/c:text`, `/g:file`). Its
/// options stand behind a `/` or a `-`, several behind one, the last of them with its value.
fn findstr(args: &[Arg]) -> Vec<Arg> {
    let mut out = words(&["grep"]);
    let mut told = false;
    let mut files = Vec::new();
    for arg in args {
        let Some(options) = arg.text.strip_prefix(['/', '-']) else {
            files.push(slashed(arg));
            continue;
        };
        let Some((letters, value)) = options.split_once(':') else {
            continue;
        };
        match letters.to_lowercase().chars().next_back() {
            Some('c') => told = true,
            // The words from a file, the names of the files to read, the folders to read in.
            Some(letter @ ('g' | 'f' | 'd')) => {
                told |= letter == 'g';
                let places = value.split(';').map(|place| Arg {
                    text: place.replace('\\', "/"),
                    ..arg.clone()
                });
                out.extend(places);
            }
            _ => {}
        }
    }
    out.extend(files.into_iter().skip(usize::from(!told)));
    out
}

/// `args` with nothing said of the first that is no option where it reads like a path (`\bname\b`, `TODO:`) and is
/// what a search looks for. One that names a disk or another computer stays, and so does every word where an option
/// says what to look for, or that nothing is.
fn behind_pattern(args: &[Arg]) -> Vec<Arg> {
    const TELLS: [&str; 7] = [
        "--regexp",
        "--file",
        "--type-list",
        "--ignore-file",
        "--exclude-from",
        "--include-from",
        "--pre",
    ];
    let tells = args.iter().any(|arg| {
        let of_letters = arg.text.starts_with('-') && !arg.text.starts_with("--");
        TELLS.iter().any(|option| arg.text.starts_with(option))
            || of_letters && arg.text.contains(['e', 'f'])
    });
    let mut out = args.to_vec();
    let pattern = args.iter().position(|arg| !arg.text.starts_with('-'));
    if let Some(at) = pattern.filter(|_| !tells) {
        let text = &out[at].text;
        let of_a_disk = text.chars().nth(1) == Some(':');
        let reads_like_a_path = text.starts_with('\\') || text.contains(':');
        if reads_like_a_path && !of_a_disk && !text.starts_with("\\\\") && !out[at].expands {
            out[at] = word(".");
        }
    }
    out
}

/// What a text for `cmd` runs, its commands joined by `&`, `&&`, `|` and `||`.
pub(crate) fn of_cmd(text: &str) -> Script {
    let mut script = Script::default();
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
            let meant = means_in_cmd(&done.words);
            done.means = meant.words;
            script.suspects.extend(meant.suspect);
            script.nested.extend(meant.nested);
            script.calls.push(done);
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
                // `"%x%"==""`: compared with nothing, which is a word all the same.
                if !quoted && word_at_hand.text.ends_with("==") {
                    word_at_hand.text.push('"');
                }
            }
            '%' => {
                started = true;
                word_at_hand.text.push('$');
                word_at_hand.expands = true;
                word_at_hand.unknown = true;
                // `%x%`, `%x:~0,3%`. A sign that ends no such name stands for itself, and what follows it counts.
                let ahead = chars.clone().take_while(|c| {
                    c.is_alphanumeric() || "_()-.:~,#$@!+*?[]{}'`=/\\".contains(*c)
                });
                let name = ahead.count();
                if chars.clone().nth(name) == Some('%') {
                    chars.nth(name);
                }
            }
            c if quoted => word_at_hand.text.push(c),
            '^' => word_at_hand.text.extend(chars.next()),
            '&' | '|' | '\n' | '(' | ')' => {
                // `2>&1`.
                if c == '&'
                    && over.is_some()
                    && !started
                    && chars.next_if(char::is_ascii_digit).is_some()
                {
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
    script
}

/// The words behind the condition of an `if`; `None` where it does not show where that ends.
fn behind_condition(args: &[Arg]) -> Option<&[Arg]> {
    let is = |at: usize, words: &[&str]| {
        args.get(at)
            .is_some_and(|arg| words.contains(&arg.text.to_lowercase().as_str()))
    };
    let at = (0..args.len()).find(|at| !is(*at, &["/i", "not"]))?;
    let next = args.get(at + 1);
    let ends = if is(at, &["exist", "defined", "errorlevel", "cmdextversion"]) {
        at + 2
    } else if let Some((_, with)) = args[at].text.split_once("==") {
        at + 1 + usize::from(with.is_empty())
    } else if let Some(with) = next.and_then(|next| next.text.strip_prefix("==")) {
        at + 2 + usize::from(with.is_empty())
    } else if is(at + 1, &["equ", "neq", "lss", "leq", "gtr", "geq"]) {
        at + 3
    } else {
        return None;
    };
    Some(args.get(ends..).unwrap_or_default())
}

/// One command of `cmd`'s in the words of a POSIX system.
fn means_in_cmd(all: &[Arg]) -> Meaning {
    let means = |words: Vec<Arg>| Meaning {
        words,
        ..Meaning::default()
    };
    let hides = |suspect: Option<String>| Meaning {
        suspect: Some(suspect),
        ..means(words(&["echo"]))
    };
    let Some((first, args)) = all.split_first() else {
        return Meaning::default();
    };
    if first.unknown {
        return hides(None);
    }
    // `@git push` is not said before it is run, `'git push'` in a `for /f` a command whose lines are read.
    let first = Arg {
        text: first.text.trim_start_matches(['@', '\'', '`']).to_owned(),
        ..first.clone()
    };
    let name = program_name(&first.text);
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
        means(out)
    };
    match name {
        "del" | "erase" | "rd" | "rmdir" => with(if option("s") { &["rm", "-r"] } else { &["rm"] }),
        "copy" => with(&["cp"]),
        "move" | "ren" | "rename" => with(&["mv"]),
        "type" => with(&["cat"]),
        "dir" => with(&["ls"]),
        "cd" | "chdir" | "pushd" => with(&["cd"]),
        "md" | "mkdir" => with(&["mkdir", "-p"]),
        "mklink" => {
            let mut out = words(&["ln", "-s", "-f"]);
            out.extend(files().skip(1));
            out.extend(files().take(1));
            means(out)
        }
        "echo" | "rem" | "set" | "ver" | "cls" | "exit" => means(words(&["echo"])),
        // The program behind them.
        "do" | "else" | "call" => means_in_cmd(args),
        "if" => match behind_condition(args) {
            Some(behind) => means_in_cmd(behind),
            None => hides(None),
        },
        "for" => {
            let at = args
                .iter()
                .position(|arg| arg.text.eq_ignore_ascii_case("do"));
            at.map_or_else(
                || means(words(&["echo"])),
                |at| means_in_cmd(&args[at + 1..]),
            )
        }
        "start" => {
            // A window's title may stand before the program, a folder behind `/d`: which it is does not always show.
            let mut behind = args;
            while let Some((word, rest)) = behind.split_first() {
                let title = word.text.is_empty() || word.text.contains(char::is_whitespace);
                if !title && !word.text.starts_with('/') {
                    break;
                }
                let of_folder = word.text.eq_ignore_ascii_case("/d");
                behind = rest.get(usize::from(of_folder)..).unwrap_or_default();
            }
            let meant = means_in_cmd(behind);
            Meaning {
                suspect: Some(meant.suspect.flatten().or(Some(texts(args)))),
                ..meant
            }
        }
        _ => of_program(&first, args),
    }
}

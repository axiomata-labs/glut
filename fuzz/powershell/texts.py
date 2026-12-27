"""Makes texts that are nearly PowerShell: the samples of Glut's reader, bent at random where a reader may slip.

PowerShell's own parser says afterwards what each of them runs (`ask.ps1`); Glut's reader is held against that by the
test `bent_texts_hide_nothing_from_the_reader`. The seed names the round: the same one makes the same texts.
"""

import json
import random
import sys
from pathlib import Path

ODD = [
    "'", '"', "`", "$", "#", "<#", "#>", "<##>", "<# ' #>", ";", "|", "&", "&&", "||", "(", ")", "{", "}", "[", "]",
    "@", "@(", "@{", "$(", ".", "..", "::", "?.", ",", ":", "-", "--", " -- ", " --% ", "=", "\n", "\r\n", "\r", " ",
    "\t", "`\n", "` ", "\u201c", "\u201d", "\u2018", "\u2019", "\u2013", "\u2014", "\u00a0", "\u0085", "\u200b", "%",
    "?", "!", "+", "*", ">", ">>", "2>", "*>", "2>&1", ">&2", "<", "~", "^", "\\", "/", "0", "1", "a", "''", '""',
    "'a'", '"a"', "'a;b'", '"a;b"', "`'", '`"', "$x", "${x}", "$_", "$x:", "@x", "$x.a", ".a", ". a", ".a()", ". a()",
    ".'a'()", ". 'a'()", ".('a')()", "\n.a()", "::a()", ":: a()", "::'a'()", "[0]", "['a']", "[int]", "[a.b]",
    " -is [a]", " -is [a] ", " -as ", " -as [a]", " -join ", " -split ", " -not ", " -and ", " -eq ", " -f ", "++",
    "if (a) { b }", "foreach ($x in a) { b }", ":a ", ":a", ":a'", "break ", "break a", "break 'a'", "continue ",
    "return ", "function a { b }", "function 'a' { b }", "function a", "switch (a) { b { c } }", "do { a } while (b)",
    "try { a } catch { b }", "trap { a }", "param($x)", "@'\na\n'@", '@"\na\n"@', "@'\n", "\n'@", '@"\n', '\n"@',
    "$(a)", "$(a;b)", '"$(a)"', "\"$(a 'b')\"", "@(a)", "@{a=b}", "@{'a'=(b)}", "@{a", "& ", ". ", "&{a}", "{a}", "(a)",
    "a,b", "a, b", " -a:b", " -a: b", " -a:$x", "-a:(b)", " -a.b", " -a'b'", " -a[0]", "1..3", "1kb", "0x1f", "1.a()",
    "$a=", "$a = b; ", "[int]$a = ", "$env:a", "$env:a = ", "${env:a}", "${a:b}", "$a:b", "%{a}", "?{a}", " #", "a#b",
    "\n#", ";;", "; ;", "e`u{27}", "`u{27}", "`0", "class a { }", "enum a { b }", "using namespace a\n", "begin { a }",
    "process { a }", "[a(')')]", "[a(']')]$x", "[a('b')]", "[a(b=1)]", "[ a ]", "[a[b]]", "[a,b]", "clean { a }", "&!",
    "(gi b)", "(gi b).Delete()", ".Delete()", ". 'Delete'()", "[IO.File]::Delete('b')", "::Delete('b')", "echo ", "gc b",
    "ls ", " | ls", " | select b", " | % { $_ }", " | ? { $_ }", " -Path ", " -ComputerName b", "@_", "{git push}",
    "$(git push)", "(git push)", "`$(git push)", " > b", " >nul", "[IO.StreamWriter]", "'b'", " -is [IO.StreamWriter]",
    "<##>", "<#b#> ", "\n.Directory", "<##>.Directory", ".Directory.Delete()", ".Directory.('Delete')()", " . 'Delete'()",
    "[0]", "<##>[0].Delete()", " <#b#> [0].Delete()", ".Delete<##>()", "<##>(b)", "?[0]", "?.Delete()", "::('Delete')('b')", ".ForEach{ rm b }", ".ForEach('Delete')", "&{", "& (gc b)", ". b",
    "$x ? a : b", " ? 1 : 2", " ?? ", "??=", "$x?", "$x?.a", "${x}?.a()", "$x?[0]", "$$", "$^", "$?", "$x++", "--$x",
]
# What must never go unseen behind whatever came before.
BEHIND = [
    "; git push", "\ngit push #'", '; rm b #"', "'; rm b #'", '"; git push #"', "\n(gi b).Delete()", " | rm",
    "; push", "\npush", "; push #'", '; push #"', "'; push #'", '"; push #"', " ; push #>", "\npush #'", '\npush #"',
    "&& push", " | push", "; push }", "; push )", ")\npush", "}\npush", "`'; push #'", "; (a).push()", "\n(a).push() #'",
]
AROUND = [
    ("& { ", " }"), ("if (a) { ", " }"), ("echo (", ")"), ('echo "$(', ')"'), ("echo $(", ")"), ("$a = ", ""),
    ("$a = @{ b = ", " }"), ("echo @(", ")"), ("a -b:(", ")"), ("(", ").c()"), ("foreach ($a in (", ")) { b }"),
    ("function f { ", " }"), ("a; ", ""), ("a | ", ""), ("", " | a"), ("", " > a"), ("switch (", ") { a { b } }"),
    ("while (", ") { a }"), ("try { ", " } finally { a }"), ("echo ", ""), ("[a.b](", ")"), ("1 -is ", ""),
]


def bent(texts: list[str], chance: random.Random) -> str:
    """One of `texts`, changed in a few places."""
    text = chance.choice(texts)
    for _ in range(chance.choice([1, 1, 1, 2, 2, 3])):
        at = chance.randint(0, len(text))
        way = chance.random()
        if way < 0.62:
            text = text[:at] + chance.choice(ODD) + text[at:]
        elif way < 0.70:
            text = text[:at] + text[at + 1 :]
        elif way < 0.76:
            other = chance.choice(texts)
            text = text[:at] + other[chance.randint(0, len(other)) :]
        elif way < 0.82:
            text = text + chance.choice(["; ", "\n", " "]) + chance.choice(texts)
        else:
            before, behind = chance.choice(AROUND)
            text = before + text + behind
    if chance.random() < 0.5:
        text += chance.choice(BEHIND)
    return text


def main() -> None:
    """Writes `sys.argv[2]` texts of the round `sys.argv[1]` to the file `sys.argv[3]`, a JSON string per line."""
    chance = random.Random(int(sys.argv[1]))
    fixtures = Path(__file__).parents[2] / "crates/glut/src/permissions/powershell/fixtures"
    samples = (fixtures / "samples.txt").read_text(encoding="utf-8").replace("\r\n", "\n").removesuffix("\n").replace("\u240d", "\r")
    texts = [text for text in samples.split("\n%%\n") if len(text) < 200]
    everyday = (fixtures / "everyday.txt").read_text(encoding="utf-8").splitlines()
    # The samples show every odd corner, what people write how it is used: as much of either.
    texts += everyday * (len(texts) // len(everyday))
    made: dict[str, None] = {}
    while len(made) < int(sys.argv[2]):
        made[bent(texts, chance)] = None
    lines = "\n".join(json.dumps(text) for text in made)
    Path(sys.argv[3]).write_text(lines + "\n", encoding="ascii", newline="\n")


main()

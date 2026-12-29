# Does the Credential Manager lose what was written while others write? Several threads, then several processes, each
# with names of its own: an entry written is read at once, and where it is not there again a little later.
param([int]$Threads = 1, [int]$Rounds = 400, [string]$Tag = '', [int]$Procs = 0)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class Vault {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Cred {
        public uint Flags, Type; public string TargetName, Comment; public long LastWritten;
        public uint BlobSize; public IntPtr Blob; public uint Persist, AttributeCount;
        public IntPtr Attributes; public string TargetAlias, UserName;
    }
    [DllImport("advapi32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CredWriteW(ref Cred cred, uint flags);
    [DllImport("advapi32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CredReadW(string target, uint type, uint flags, out IntPtr cred);
    [DllImport("advapi32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CredDeleteW(string target, uint type, uint flags);
    [DllImport("advapi32")] static extern void CredFree(IntPtr cred);

    static int Write(string name, byte[] secret) {
        var blob = Marshal.AllocHGlobal(secret.Length);
        try {
            Marshal.Copy(secret, 0, blob, secret.Length);
            var cred = new Cred { Type = 1, TargetName = name, UserName = "u", Blob = blob,
                BlobSize = (uint)secret.Length, Persist = 2 };
            return CredWriteW(ref cred, 0) ? 0 : Marshal.GetLastWin32Error();
        } finally { Marshal.FreeHGlobal(blob); }
    }
    static int Read(string name) {
        IntPtr cred;
        if (!CredReadW(name, 1, 0, out cred)) return Marshal.GetLastWin32Error();
        CredFree(cred);
        return 0;
    }

    public static string Run(string tag, int threads, int rounds) {
        var said = new ConcurrentQueue<string>();
        int refused = 0, missing = 0, back = 0, gone = 0, stays = 0;
        var watch = Stopwatch.StartNew();
        var all = new Thread[threads];
        for (int t = 0; t < threads; t++) {
            int at = t;
            all[t] = new Thread(() => {
                string kept = "glut-probe-" + tag + "-" + at + ":kept", churn = "glut-probe-" + tag + "-" + at + ":churn";
                var small = Encoding.UTF8.GetBytes("of one");
                var large = new byte[2560];
                for (int i = 0; i < rounds; i++) {
                    int err = Write(kept, small);
                    if (err != 0) { Interlocked.Increment(ref refused); said.Enqueue("write " + err); continue; }
                    for (int again = 0; again < 3; again++) {
                        err = Read(kept);
                        if (err == 0) { Write(churn, large); CredDeleteW(churn, 1, 0); continue; }
                        Interlocked.Increment(ref missing);
                        int waited = 0;
                        while (waited < 2000 && Read(kept) != 0) { Thread.Sleep(10); waited += 10; }
                        if (waited < 2000) { Interlocked.Increment(ref back); said.Enqueue("read " + err + ", back after " + waited + " ms"); }
                        else { Interlocked.Increment(ref gone); said.Enqueue("read " + err + ", gone"); }
                        break;
                    }
                    CredDeleteW(kept, 1, 0);
                    if (Read(kept) == 0) Interlocked.Increment(ref stays);
                }
            });
            all[t].Start();
        }
        foreach (var thread in all) thread.Join();
        var text = new StringBuilder();
        text.AppendFormat("{0}: {1} threads x {2} rounds in {3} ms: refused {4}, missing {5} (back {6}, gone {7}), deleted but there {8}",
            tag, threads, rounds, watch.ElapsedMilliseconds, refused, missing, back, gone, stays);
        int told = 0; string one;
        while (told++ < 8 && said.TryDequeue(out one)) text.Append("\n    " + one);
        return text.ToString();
    }
}
'@

if ($Tag) { [Vault]::Run($Tag, $Threads, $Rounds); return }
foreach ($n in 1, 2, 4, 8) { [Vault]::Run("t$n", $n, $Rounds) }
foreach ($n in 2, 4) {
    "$n processes:"
    1..$n | ForEach-Object -ThrottleLimit $n -Parallel {
        pwsh -NoProfile -File $using:PSCommandPath -Tag "p$_" -Threads 1 -Rounds $using:Rounds
    }
}

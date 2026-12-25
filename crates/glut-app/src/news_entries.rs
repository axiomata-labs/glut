//! Every release's highlights as plain data, with no dependency: the terminal UI shows them (`news.rs`) and the
//! website's News page is built from the same file (`crates/xtask/src/site/news.rs` takes it in by its path) — one
//! text for both, written once per release.

/// One release's highlights.
pub struct Entry {
    pub version: &'static str,
    pub en: &'static [&'static str],
    pub de: &'static [&'static str],
    pub fr: &'static [&'static str],
    pub it: &'static [&'static str],
    pub es: &'static [&'static str],
    pub zh: &'static [&'static str],
    pub ja: &'static [&'static str],
    pub pt: &'static [&'static str],
}

/// Every release's highlights, newest first.
pub const NEWS: &[Entry] = &[
    Entry {
        version: "0.3.0",
        en: &[
            "`auto` asks far less. What the undo brings back or a build makes again just runs. What neither would \
             bring back is set aside first where it can be, and comes back with the undo as well. A push, a publish, \
             `sudo` and a deletion that is final still ask.",
            "The task list keeps up by itself: beside the run Glut asks how far the model is and ticks off what is \
             done. `/budget 2` stops a session before it costs more than that, in money or tokens, and `/copy` puts \
             the last answer on the clipboard.",
            "Many more of vi's keys (`/vim`): text objects such as `ciw` and `da(`, counts, `.` to do it again, \
             Visual mode, undo and redo step by step.",
            "`⌃X` shows what may follow it, and a command that sets something opens a list when given alone. The \
             panel now opens in a narrow terminal too, and the help is sorted by topic.",
            "`/projects` gathers a repository's folders and worktrees as one project, and a session is open in one \
             place at a time. A skill runs by its own name (`/deploy the site`), and `glut mcp add` takes a whole \
             copied line from Claude Code, Codex or Gemini.",
        ],
        de: &[
            "`auto` fragt viel seltener. Was sich zurückholen lässt oder ein Build neu erzeugt, läuft einfach. Was \
             keins von beiden zurückbrächte, legt Glut vorher beiseite, wo das geht, und es kommt mit dem \
             Rückgängigmachen ebenfalls zurück. Ein Push, eine Veröffentlichung, `sudo` und ein endgültiges Löschen \
             fragen weiterhin.",
            "Die Aufgabenliste führt sich selbst nach: Glut fragt neben dem Lauf, wie weit das Modell ist, und hakt \
             Erledigtes ab. `/budget 2` hält eine Session an, bevor sie mehr kostet, in Geld oder Tokens, und `/copy` \
             legt die letzte Antwort in die Zwischenablage.",
            "Viel mehr Tasten von vi (`/vim`): Textobjekte wie `ciw` und `da(`, Zahlen davor, `.` zum Wiederholen, \
             der Visual-Modus, Rückgängig und Wiederholen Schritt für Schritt.",
            "`⌃X` zeigt, was darauf folgen kann, und ein Befehl, der etwas einstellt, öffnet allein eine Liste. Das \
             Panel geht jetzt auch in einem schmalen Terminal auf, und die Hilfe ist nach Themen sortiert.",
            "`/projects` fasst Ordner und Worktrees eines Repositorys zu einem Projekt zusammen, und eine Session ist \
             immer nur an einer Stelle offen. Ein Skill startet mit seinem eigenen Namen (`/deploy the site`), und \
             `glut mcp add` nimmt eine ganze kopierte Zeile von Claude Code, Codex oder Gemini.",
        ],
        fr: &[
            "`auto` demande bien moins souvent. Ce que l'annulation ramène ou qu'un build recrée s'exécute sans \
             question. Ce que ni l'un ni l'autre ne ramènerait est d'abord mis de côté quand c'est possible, et \
             revient aussi avec l'annulation. Un push, une publication, `sudo` et une suppression définitive \
             demandent toujours.",
            "La liste des tâches se tient à jour toute seule : à côté du travail, Glut demande où en est le modèle et \
             coche ce qui est fait. `/budget 2` arrête une session avant qu'elle ne coûte plus, en argent ou en \
             tokens, et `/copy` met la dernière réponse dans le presse-papiers.",
            "Beaucoup plus de touches de vi (`/vim`) : objets de texte comme `ciw` et `da(`, compteurs, `.` pour \
             refaire, mode Visual, annuler et rétablir pas à pas.",
            "`⌃X` montre ce qui peut suivre, et une commande de réglage donnée seule ouvre une liste. Le panneau \
             s'ouvre désormais aussi dans un terminal étroit, et l'aide est classée par sujet.",
            "`/projects` réunit les dossiers et les worktrees d'un dépôt en un seul projet, et une session n'est \
             ouverte qu'à un endroit à la fois. Un skill se lance par son propre nom (`/deploy the site`), et `glut \
             mcp add` accepte une ligne entière copiée de Claude Code, Codex ou Gemini.",
        ],
        it: &[
            "`auto` chiede molto meno. Ciò che l'annullamento riporta indietro o che una build ricrea parte senza \
             domande. Ciò che nessuno dei due riporterebbe viene prima messo da parte, se possibile, e torna \
             anch'esso con l'annullamento. Un push, una pubblicazione, `sudo` e una cancellazione definitiva chiedono \
             ancora.",
            "L'elenco delle attività si aggiorna da solo: accanto al lavoro Glut chiede a che punto è il modello e \
             spunta ciò che è fatto. `/budget 2` ferma una sessione prima che costi di più, in denaro o in token, e \
             `/copy` mette l'ultima risposta negli appunti.",
            "Molti più tasti di vi (`/vim`): oggetti di testo come `ciw` e `da(`, numeri davanti, `.` per ripetere, \
             la modalità Visual, annulla e ripristina passo per passo.",
            "`⌃X` mostra che cosa può seguire, e un comando che imposta qualcosa, dato da solo, apre un elenco. Il \
             pannello ora si apre anche in un terminale stretto e l'aiuto è ordinato per argomento.",
            "`/projects` riunisce le cartelle e i worktree di un repository in un solo progetto, e una sessione è \
             aperta in un posto solo alla volta. Una skill parte con il proprio nome (`/deploy the site`), e `glut \
             mcp add` accetta un'intera riga copiata da Claude Code, Codex o Gemini.",
        ],
        es: &[
            "`auto` pregunta mucho menos. Lo que el deshacer recupera o un build vuelve a crear se ejecuta sin más. \
             Lo que ninguno de los dos devolvería se aparta antes, si se puede, y también vuelve al deshacer. Un \
             push, una publicación, `sudo` y un borrado definitivo siguen preguntando.",
            "La lista de tareas se mantiene al día sola: junto al trabajo, Glut pregunta por dónde va el modelo y \
             marca lo que está hecho. `/budget 2` detiene una sesión antes de que cueste más, en dinero o en tokens, \
             y `/copy` pone la última respuesta en el portapapeles.",
            "Muchas más teclas de vi (`/vim`): objetos de texto como `ciw` y `da(`, números delante, `.` para \
             repetir, el modo Visual, y deshacer y rehacer paso a paso.",
            "`⌃X` muestra qué puede seguirle, y un comando que ajusta algo abre una lista si va solo. El panel se \
             abre ahora también en un terminal estrecho y la ayuda está ordenada por temas.",
            "`/projects` reúne las carpetas y los worktrees de un repositorio en un solo proyecto, y una sesión está \
             abierta en un solo lugar a la vez. Un skill se inicia con su propio nombre (`/deploy the site`), y `glut \
             mcp add` acepta una línea entera copiada de Claude Code, Codex o Gemini.",
        ],
        zh: &[
            "`auto` 的询问大幅减少。可以撤销的，或构建能重新生成的，直接运行。两者都无法恢复的内容会尽可能先另存，撤销时同样会回来。推送、发布、`sudo` 和无法挽回的删除仍会询问。",
            "任务列表会自动跟进：Glut 在运行的同时询问模型进展到哪里，并勾掉已完成的项目。`/budget 2` 会在会话花费超过该限额之前停下，可按金额或 token 设定；`/copy` 把最后一次回答放进剪贴板。",
            "支持更多 vi 按键（`/vim`）：`ciw`、`da(` 等文本对象，数字前缀，用 `.` 重复，Visual 模式，以及逐步撤销和重做。",
            "`⌃X` 会显示接下来可按的键；用于设置的命令单独输入时会打开列表。面板现在在较窄的终端里也能打开，帮助按类别排列。",
            "`/projects` 把同一仓库的文件夹和工作树归为一个项目，一个会话同一时间只在一处打开。技能可以直接用自己的名字启动（`/deploy the site`），`glut mcp add` 可接受从 Claude Code、Codex 或 Gemini 复制的整行命令。",
        ],
        ja: &[
            "`auto` の確認が大幅に減りました。元に戻せるものや、ビルドで作り直せるものは、そのまま実行します。どちらでも戻らないものは、可能なかぎり先に退避し、元に戻す操作で一緒に戻ります。プッシュ、公開、`sudo`、取り返しのつかない削除は、これまでどおり確認します。",
            "タスク一覧が自動で進むようになりました。Glut が作業と並行してモデルに進み具合をたずね、終わった項目にチェックを付けます。`/budget 2` はセッションがその金額（またはトークン数）を超える前に止め、`/copy` は最後の回答をクリップボードに入れます。",
            "vi のキーが大幅に増えました（`/vim`）。`ciw` や `da(` などのテキストオブジェクト、回数指定、`.` での繰り返し、Visual モード、1 段階ずつの取り消しとやり直しが使えます。",
            "`⌃X` を押すと、続けて押せるキーが表示されます。設定のコマンドは、単独で入力すると一覧が開きます。パネルは幅の狭いターミナルでも開き、ヘルプはトピック別に並びます。",
            "`/projects` は、同じリポジトリのフォルダーとワークツリーを 1 つのプロジェクトにまとめ、セッションは一度に 1 か所でだけ開きます。スキルは自分の名前で起動でき（`/deploy the site`）、`glut mcp add` は、Claude Code、Codex、Gemini からコピーした行をそのまま受け取ります。",
        ],
        pt: &[
            "O `auto` pergunta muito menos. O que o desfazer traz de volta ou um build recria simplesmente roda. O \
             que nenhum dos dois recuperaria é guardado antes, quando possível, e também volta ao desfazer. Um push, \
             uma publicação, `sudo` e uma exclusão definitiva continuam perguntando.",
            "A lista de tarefas se mantém em dia sozinha: ao lado do trabalho, o Glut pergunta em que ponto o modelo \
             está e marca o que está feito. `/budget 2` para uma sessão antes que ela custe mais, em dinheiro ou em \
             tokens, e `/copy` põe a última resposta na área de transferência.",
            "Muito mais teclas do vi (`/vim`): objetos de texto como `ciw` e `da(`, números na frente, `.` para \
             repetir, o modo Visual, e desfazer e refazer passo a passo.",
            "`⌃X` mostra o que pode vir depois, e um comando que ajusta algo abre uma lista quando dado sozinho. O \
             painel agora abre também em um terminal estreito, e a ajuda está ordenada por tema.",
            "`/projects` reúne as pastas e os worktrees de um repositório em um só projeto, e uma sessão fica aberta \
             em um lugar de cada vez. Uma skill começa pelo próprio nome (`/deploy the site`), e `glut mcp add` \
             aceita uma linha inteira copiada do Claude Code, Codex ou Gemini.",
        ],
    },
    Entry {
        version: "0.2.2",
        en: &[
            "A security release — please update. On macOS a command could get at what the sandbox keeps from it \
             by copying a whole folder or moving it away: `.env` files, sign-ins, git's own settings. Those ways \
             are closed.",
            "Taking over a worktree's branch now checks everything the branch brings, however deep it lies. And \
             the daily clean-up follows no link that a command may have put in its way.",
            "On macOS a command no longer sees the environment of your other programs, nor the `.env` files of \
             your other projects. Forty more places with sign-ins and histories are closed to commands.",
        ],
        de: &[
            "Eine Sicherheitsversion — bitte aktualisieren. Auf macOS kam ein Befehl an Dinge heran, die ihm die \
             Sandbox verwehrt, indem er einen ganzen Ordner kopierte oder verschob: `.env`-Dateien, Anmeldungen, \
             Gits eigene Einstellungen. Diese Wege sind zu.",
            "Wird der Zweig eines Worktrees übernommen, prüft Glut jetzt alles, was er mitbringt, egal wie tief \
             es liegt. Und das tägliche Aufräumen folgt keinem Link mehr, den ein Befehl ihm hingelegt haben \
             könnte.",
            "Auf macOS sieht ein Befehl die Umgebung deiner anderen Programme nicht mehr, und auch nicht die \
             `.env`-Dateien deiner anderen Projekte. Vierzig weitere Orte mit Anmeldungen und Verläufen sind für \
             Befehle gesperrt.",
        ],
        fr: &[
            "Une version de sécurité — mets à jour, s'il te plaît. Sur macOS, une commande pouvait atteindre ce \
             que le bac à sable lui interdit en copiant ou en déplaçant un dossier entier : fichiers `.env`, \
             identifiants, réglages propres à git. Ces chemins sont fermés.",
            "Quand tu reprends la branche d'un worktree, Glut vérifie désormais tout ce qu'elle apporte, à \
             n'importe quelle profondeur. Et le nettoyage quotidien ne suit plus aucun lien qu'une commande \
             aurait pu placer sur son passage.",
            "Sur macOS, une commande ne voit plus l'environnement de tes autres programmes, ni les fichiers \
             `.env` de tes autres projets. Quarante emplacements de plus, avec des identifiants et des \
             historiques, sont fermés aux commandes.",
        ],
        it: &[
            "Una versione di sicurezza — aggiorna, per favore. Su macOS un comando poteva arrivare a ciò che la \
             sandbox gli nega copiando o spostando un'intera cartella: file `.env`, accessi, le impostazioni \
             proprie di git. Queste strade sono chiuse.",
            "Quando riprendi il branch di un worktree, Glut ora controlla tutto ciò che porta, a qualsiasi \
             profondità. E la pulizia quotidiana non segue più nessun link che un comando potrebbe averle messo \
             davanti.",
            "Su macOS un comando non vede più l'ambiente degli altri tuoi programmi, né i file `.env` degli altri \
             tuoi progetti. Altri quaranta posti con accessi e cronologie sono chiusi ai comandi.",
        ],
        es: &[
            "Una versión de seguridad: actualiza, por favor. En macOS, un comando podía llegar a lo que la \
             sandbox le niega copiando o moviendo una carpeta entera: archivos `.env`, credenciales, los ajustes \
             propios de git. Esos caminos están cerrados.",
            "Al incorporar la rama de un worktree, Glut comprueba ahora todo lo que trae, a cualquier \
             profundidad. Y la limpieza diaria ya no sigue ningún enlace que un comando le haya podido poner \
             delante.",
            "En macOS, un comando ya no ve el entorno de tus otros programas ni los archivos `.env` de tus otros \
             proyectos. Otros cuarenta lugares con credenciales e historiales quedan cerrados a los comandos.",
        ],
        zh: &[
            "安全更新，请尽快升级。在 macOS 上，命令可以通过整体复制或移动文件夹，接触到沙箱本应禁止的内容：`.env` 文件、登录凭据、git 自身的设置。这些途径现已关闭。",
            "接管工作树的分支时，Glut 现在会检查它带来的全部内容，无论位于多深的目录。每日清理也不会再跟随命令可能事先放置的链接。",
            "在 macOS 上，命令不再能看到你其他程序的环境变量，也不再能读取你其他项目的 `.env` 文件。另有四十处存放登录凭据和历史记录的位置对命令关闭。",
        ],
        ja: &[
            "セキュリティ更新です。アップデートしてください。macOS では、コマンドがフォルダーを丸ごとコピーまたは移動することで、サンドボックスが禁じているもの（`.env` ファイル、ログイン情報、git 自身の設定）に届くことがありました。この抜け道をふさぎました。",
            "ワークツリーのブランチを取り込むとき、どれほど深い場所にあっても、持ち込まれるものをすべて確認するようになりました。毎日の片付けが、コマンドの置いたリンクをたどることもなくなりました。",
            "macOS では、コマンドからほかのプログラムの環境変数や、ほかのプロジェクトの `.env` ファイルが見えなくなりました。ログイン情報や履歴のある場所を、さらに40か所コマンドに対して閉じました。",
        ],
        pt: &[
            "Uma versão de segurança — atualize, por favor. No macOS, um comando podia chegar ao que a sandbox \
             lhe nega copiando ou movendo uma pasta inteira: arquivos `.env`, credenciais, as configurações do \
             próprio git. Esses caminhos estão fechados.",
            "Ao incorporar o branch de um worktree, o Glut agora verifica tudo o que ele traz, em qualquer \
             profundidade. E a limpeza diária não segue mais nenhum link que um comando possa ter colocado no \
             caminho.",
            "No macOS, um comando não vê mais o ambiente dos seus outros programas, nem os arquivos `.env` dos \
             seus outros projetos. Mais quarenta lugares com credenciais e históricos estão fechados aos \
             comandos.",
        ],
    },
    Entry {
        version: "0.2.1",
        en: &[
            "A security release — please update. Code mode's JavaScript engine is renewed: the old one had memory \
             bugs a script could have used to get out of Glut.",
            "The runtime for plugins is renewed too; it closes three known gaps. And a plugin's update can no \
             longer bring in another plugin.",
            "More scripts that run on past their time limit or your stop are ended now, and one that could \
             crash Glut no longer can.",
        ],
        de: &[
            "Eine Sicherheitsversion — bitte aktualisieren. Die JavaScript-Engine des Code-Modus ist erneuert: \
             Die alte hatte Speicherfehler, über die ein Skript aus Glut hätte ausbrechen können.",
            "Auch die Laufzeit für Plugins ist erneuert; sie schließt drei bekannte Lücken. Und das Update \
             eines Plugins kann kein anderes Plugin mehr hereinbringen.",
            "Mehr Skripte, die über ihr Zeitlimit oder deinen Stopp hinaus weiterlaufen, werden jetzt beendet; \
             eines, das Glut abstürzen lassen konnte, kann das nicht mehr.",
        ],
        fr: &[
            "Une version de sécurité — mets à jour, s'il te plaît. Le moteur JavaScript du mode code est \
             renouvelé : l'ancien avait des erreurs de mémoire par lesquelles un script aurait pu sortir de Glut.",
            "L'environnement d'exécution des plugins est renouvelé aussi ; il ferme trois failles connues. Et \
             la mise à jour d'un plugin ne peut plus en apporter un autre.",
            "Davantage de scripts qui continuent au-delà de leur limite de temps ou de ton arrêt sont \
             maintenant terminés, et un script qui pouvait faire planter Glut ne le peut plus.",
        ],
        it: &[
            "Una versione di sicurezza — aggiorna, per favore. Il motore JavaScript della modalità codice è \
             rinnovato: quello vecchio aveva errori di memoria con cui uno script avrebbe potuto uscire da Glut.",
            "Anche l'ambiente di esecuzione dei plugin è rinnovato; chiude tre falle note. E l'aggiornamento di \
             un plugin non può più portarne dentro un altro.",
            "Ora vengono terminati più script che continuano oltre il loro limite di tempo o il tuo stop, e uno \
             che poteva mandare in crash Glut non può più farlo.",
        ],
        es: &[
            "Una versión de seguridad: actualiza, por favor. El motor de JavaScript del modo código está \
             renovado: el anterior tenía errores de memoria con los que un script podría haber salido de Glut.",
            "También está renovado el entorno de ejecución de los plugins; cierra tres fallos conocidos. Y la \
             actualización de un plugin ya no puede traer otro distinto.",
            "Ahora se terminan más scripts que siguen más allá de su límite de tiempo o de tu parada, y uno que \
             podía hacer que Glut se cerrara ya no puede.",
        ],
        zh: &[
            "安全更新，请尽快升级。代码模式的 JavaScript 引擎已更新：旧引擎存在内存错误，脚本可能借此逃出 Glut。",
            "插件的运行时也已更新，修复了三个已知漏洞；插件更新也不会再带入另一个插件。",
            "更多超过时间限制或在你停止之后仍继续运行的脚本现在会被终止；一种可能让 Glut 崩溃的脚本也不再起作用。",
        ],
        ja: &[
            "セキュリティ更新です。アップデートしてください。コードモードの JavaScript エンジンを新しくしました。以前のものには、スクリプトが Glut \
             の外へ抜け出せるおそれのあるメモリの不具合がありました。",
            "プラグインの実行環境も新しくし、既知の脆弱性を3件修正しました。プラグインの更新で別のプラグインが入り込むこともなくなりました。",
            "制限時間やあなたの停止を過ぎても動き続けるスクリプトを、より多くの場合に終了するようにしました。Glut を異常終了させるおそれのあったスクリプトも防ぎます。",
        ],
        pt: &[
            "Uma versão de segurança — atualize, por favor. O motor de JavaScript do modo código foi renovado: o \
             antigo tinha erros de memória que um script poderia ter usado para sair do Glut.",
            "O ambiente de execução dos plugins também foi renovado; ele fecha três falhas conhecidas. E a \
             atualização de um plugin não pode mais trazer outro.",
            "Mais scripts que continuam além do seu limite de tempo ou da sua parada agora são encerrados, e um \
             que podia derrubar o Glut não pode mais.",
        ],
    },
    Entry {
        version: "0.2.0",
        en: &[
            "Plugins: tools for the model in WebAssembly. `glut plugin add owner/repo` installs one after showing the \
             rights it asks for.",
            "What a plugin does in your project — a command, a file read — goes through the gate and the sandbox like \
             the model's own; an \"always\" on its card holds for that plugin alone.",
            "The Plugins tab (⌃X P, `/plugins`): each plugin's rights, its updates, one step back and its own page of \
             settings.",
            "The first plugin, `axiomata-labs/glut-test-summary`, runs your tests and hands the model only what \
             failed; the template `axiomata-labs/axiomata-plugin-template` starts your own.",
            "Glut's own commands that change your setup (`glut plugin`, `mcp`, `providers`, …) are asked in `auto` \
             too.",
        ],
        de: &[
            "Plugins: Werkzeuge für das Modell in WebAssembly. `glut plugin add owner/repo` installiert eines, nachdem \
             es gezeigt hat, welche Rechte es verlangt.",
            "Was ein Plugin in deinem Projekt tut — ein Befehl, eine gelesene Datei —, geht wie beim Modell selbst \
             durch Gluts Gate und die Sandbox; ein „immer“ auf seiner Karte gilt nur für dieses Plugin.",
            "Der Reiter Plugins (⌃X P, `/plugins`): die Rechte jedes Plugins, seine Updates, ein Schritt zurück und \
             seine eigene Seite mit Einstellungen.",
            "Das erste Plugin, `axiomata-labs/glut-test-summary`, lässt deine Tests laufen und gibt dem Modell nur, \
             was fehlschlug; mit der Vorlage `axiomata-labs/axiomata-plugin-template` baust du dein eigenes.",
            "Glut-Befehle, die deine Einrichtung ändern (`glut plugin`, `mcp`, `providers`, …), werden auch in \
             `auto` gefragt.",
        ],
        fr: &[
            "Les plugins : des outils pour le modèle en WebAssembly. `glut plugin add owner/repo` en installe un après \
             avoir montré les droits qu'il demande.",
            "Ce qu'un plugin fait dans ton projet — une commande, un fichier lu — passe par le portail et le bac à \
             sable comme pour le modèle lui-même ; un « toujours » sur sa carte ne vaut que pour ce plugin.",
            "L'onglet Plugins (⌃X P, `/plugins`) : les droits de chaque plugin, ses mises à jour, un pas en arrière et \
             sa propre page de réglages.",
            "Le premier plugin, `axiomata-labs/glut-test-summary`, lance tes tests et ne donne au modèle que ce qui a \
             échoué ; le gabarit `axiomata-labs/axiomata-plugin-template` lance le tien.",
            "Les commandes de Glut qui changent ta configuration (`glut plugin`, `mcp`, `providers`, …) sont \
             demandées aussi en `auto`.",
        ],
        it: &[
            "Plugin: strumenti per il modello in WebAssembly. `glut plugin add owner/repo` ne installa uno dopo aver \
             mostrato i diritti che chiede.",
            "Ciò che un plugin fa nel tuo progetto — un comando, un file letto — passa dal cancello e dalla sandbox \
             come per il modello stesso; un «sempre» sulla sua scheda vale solo per quel plugin.",
            "La scheda Plugin (⌃X P, `/plugins`): i diritti di ogni plugin, i suoi aggiornamenti, un passo indietro e \
             la sua pagina di impostazioni.",
            "Il primo plugin, `axiomata-labs/glut-test-summary`, esegue i tuoi test e dà al modello solo ciò che è \
             fallito; il template `axiomata-labs/axiomata-plugin-template` avvia il tuo.",
            "I comandi di Glut che cambiano la tua configurazione (`glut plugin`, `mcp`, `providers`, …) vengono \
             chiesti anche in `auto`.",
        ],
        es: &[
            "Plugins: herramientas para el modelo en WebAssembly. `glut plugin add owner/repo` instala uno después de \
             mostrar los derechos que pide.",
            "Lo que un plugin hace en tu proyecto — un comando, un archivo leído — pasa por la puerta y el sandbox \
             como lo del propio modelo; un «siempre» en su tarjeta vale solo para ese plugin.",
            "La pestaña Plugins (⌃X P, `/plugins`): los derechos de cada plugin, sus actualizaciones, un paso atrás y \
             su propia página de ajustes.",
            "El primer plugin, `axiomata-labs/glut-test-summary`, ejecuta tus pruebas y da al modelo solo lo que \
             falló; la plantilla `axiomata-labs/axiomata-plugin-template` empieza el tuyo.",
            "Los comandos de Glut que cambian tu configuración (`glut plugin`, `mcp`, `providers`, …) también se \
             preguntan en `auto`.",
        ],
        zh: &[
            "插件：在 WebAssembly 中为模型提供工具。`glut plugin add owner/repo` 会先展示它要求的权限，再安装。",
            "插件在你的项目中所做的事——一条命令、一次读取文件——都像模型自己的操作一样经过 Glut 的关卡和沙箱；其卡片上的“始终”只对该插件有效。",
            "插件标签页（⌃X P，`/plugins`）：每个插件的权限、更新、退回一步以及它自己的设置页。",
            "第一个插件 `axiomata-labs/glut-test-summary` 运行你的测试，只把失败的部分交给模型；用模板 \
             `axiomata-labs/axiomata-plugin-template` 开始编写你自己的插件。",
            "会更改你配置的 Glut 命令（`glut plugin`、`mcp`、`providers` 等）在 `auto` 模式下也会询问。",
        ],
        ja: &[
            "プラグイン：WebAssembly で動くモデル用のツールです。`glut plugin add owner/repo` は、求める権限を示してからインストールします。",
            "プラグインがプロジェクトで行うこと（コマンド、ファイルの読み取り）は、モデル自身と同じくゲートとサンドボックスを通ります。カード上の「常に」はそのプラグインだけに有効です。",
            "プラグインタブ（⌃X P、`/plugins`）：各プラグインの権限、更新、一つ前に戻す操作、専用の設定ページ。",
            "最初のプラグイン `axiomata-labs/glut-test-summary` はテストを実行し、失敗したものだけをモデルに渡します。テンプレート \
             `axiomata-labs/axiomata-plugin-template` で自作を始められます。",
            "設定を変える Glut のコマンド（`glut plugin`、`mcp`、`providers` など）は `auto` でも確認されます。",
        ],
        pt: &[
            "Plugins: ferramentas para o modelo em WebAssembly. `glut plugin add owner/repo` instala um depois de \
             mostrar os direitos que ele pede.",
            "O que um plugin faz no seu projeto — um comando, um arquivo lido — passa pelo portão e pelo sandbox como \
             o que o próprio modelo faz; um «sempre» no cartão dele vale só para esse plugin.",
            "A aba Plugins (⌃X P, `/plugins`): os direitos de cada plugin, suas atualizações, um passo atrás e a \
             própria página de ajustes.",
            "O primeiro plugin, `axiomata-labs/glut-test-summary`, roda seus testes e entrega ao modelo só o que \
             falhou; o template `axiomata-labs/axiomata-plugin-template` começa o seu.",
            "Os comandos do Glut que mudam sua configuração (`glut plugin`, `mcp`, `providers`, …) também são \
             perguntados em `auto`.",
        ],
    },
    Entry {
        version: "0.1.2",
        en: &[
            "A question reads at a glance: what Glut asks about stands apart and in bold, the mode in the card's \
             title.",
            "Under it Glut says why it asks — \"it deletes recursively\", a rule of yours — where that is more than \
             the mode.",
            "The choices say how long they hold: `this session: git push *`, one under the other, so you see how far \
             each reaches.",
            "On Ubuntu the install script names the one AppArmor step the sandbox needs.",
        ],
        de: &[
            "Eine Frage ist auf einen Blick zu lesen: Worum es geht, steht frei und fett, der Modus im Titel der \
             Karte.",
            "Darunter sagt Glut, warum es fragt — „it deletes recursively“, eine deiner Regeln —, wo das mehr ist als \
             der Modus.",
            "Die Auswahl sagt, wie lange sie gilt: `diese Session: git push *`, eine unter der anderen — so siehst du, \
             wie weit jede reicht.",
            "Unter Ubuntu nennt das Installationsskript den einen AppArmor-Schritt, den die Sandbox braucht.",
        ],
        fr: &[
            "Une question se lit d'un coup d'œil : ce que Glut demande est à part et en gras, le mode dans le titre de \
             la carte.",
            "En dessous, Glut dit pourquoi il demande — « it deletes recursively », une de vos règles — quand c'est \
             plus que le mode.",
            "Les choix disent combien de temps ils valent : `cette session : git push *`, l'un sous l'autre, pour voir \
             jusqu'où va chacun.",
            "Sous Ubuntu, le script d'installation indique la seule étape AppArmor dont le bac à sable a besoin.",
        ],
        it: &[
            "Una domanda si legge a colpo d'occhio: ciò che Glut chiede sta a parte e in grassetto, la modalità nel \
             titolo della scheda.",
            "Sotto, Glut dice perché chiede — «it deletes recursively», una tua regola — quando è più della modalità.",
            "Le scelte dicono quanto valgono: `questa sessione: git push *`, una sotto l'altra, così vedi fin dove \
             arriva ciascuna.",
            "Su Ubuntu lo script di installazione indica l'unico passo AppArmor che serve alla sandbox.",
        ],
        es: &[
            "Una pregunta se lee de un vistazo: lo que Glut pregunta va aparte y en negrita, el modo en el título de \
             la tarjeta.",
            "Debajo, Glut dice por qué pregunta — «it deletes recursively», una regla tuya — cuando es más que el \
             modo.",
            "Las opciones dicen cuánto duran: `esta sesión: git push *`, una bajo la otra, para ver hasta dónde llega \
             cada una.",
            "En Ubuntu, el script de instalación indica el único paso de AppArmor que necesita el sandbox.",
        ],
        zh: &[
            "提问一目了然：Glut 要问的内容单独加粗显示，模式写在卡片标题里。",
            "下方说明为什么要问——“it deletes recursively”、你的某条规则——只要原因不仅仅是模式。",
            "选项写明有效多久：`本会话：git push *`，上下对齐，一眼看出各自的范围。",
            "在 Ubuntu 上，安装脚本会给出沙箱所需的那一步 AppArmor 设置。",
        ],
        ja: &[
            "質問がひと目で読めます。Glut が尋ねる内容は独立して太字で、モードはカードのタイトルに表示されます。",
            "その下に、なぜ尋ねるのかを示します（「it deletes recursively」やあなたのルールなど）。理由がモードだけの場合は表示しません。",
            "選択肢は有効期間を示します：`このセッション: git push *`。縦に並ぶので、それぞれの範囲がすぐわかります。",
            "Ubuntu では、サンドボックスに必要な AppArmor の手順をインストールスクリプトが示します。",
        ],
        pt: &[
            "Uma pergunta lê-se num relance: o que o Glut pergunta fica à parte e em negrito, o modo no título do \
             cartão.",
            "Por baixo, o Glut diz porque pergunta — «it deletes recursively», uma regra tua — quando é mais do que o \
             modo.",
            "As opções dizem quanto tempo valem: `esta sessão: git push *`, uma sob a outra, para veres até onde vai \
             cada uma.",
            "No Ubuntu, o script de instalação indica o único passo de AppArmor de que a sandbox precisa.",
        ],
    },
    Entry {
        version: "0.1.1",
        en: &[
            "Agents work together: they see who else works and where (⌃X T, the Team tab), ask each other and get the \
             answer back.",
            "A lead starts a small team of helpers — each in the sandbox, none with more rights than its lead — and \
             takes their work over with `take_work`, judged like its own edits.",
            "Fewer questions: `xargs` over listed files counts as reading.",
            "Glut shows in the footer when a newer version is out (`/update`), and once what is new (`/news`).",
        ],
        de: &[
            "Agenten arbeiten zusammen: Sie sehen, wer sonst arbeitet und wo (⌃X T, Reiter Team), fragen einander und \
             bekommen die Antwort zurück.",
            "Eine Leitung startet ein kleines Team von Helfern — jeder in der Sandbox, keiner mit mehr Rechten als die \
             Leitung — und übernimmt ihre Arbeit mit `take_work`, geprüft wie eigene Änderungen.",
            "Weniger Rückfragen: `xargs` über aufgezählte Dateien gilt als Lesen.",
            "Glut zeigt im Fuß, wenn eine neuere Version da ist (`/update`), und einmal, was neu ist (`/news`).",
        ],
        fr: &[
            "Les agents travaillent ensemble : ils voient qui d'autre travaille et où (⌃X T, l'onglet Équipe), se \
             sollicitent et reçoivent la réponse.",
            "Un meneur lance une petite équipe d'aides — chacune dans le bac à sable, aucune avec plus de droits que \
             lui — et reprend leur travail avec `take_work`, jugé comme ses propres modifications.",
            "Moins de questions : `xargs` sur des fichiers listés compte comme une lecture.",
            "Glut indique dans le pied quand une nouvelle version est sortie (`/update`), et une fois ce qui est neuf \
             (`/news`).",
        ],
        it: &[
            "Gli agenti lavorano insieme: vedono chi altro lavora e dove (⌃X T, la scheda Team), si chiedono aiuto e \
             ricevono la risposta.",
            "Un capo avvia una piccola squadra di aiutanti — ognuno nella sandbox, nessuno con più diritti del capo — \
             e \
             ne prende il lavoro con `take_work`, giudicato come le proprie modifiche.",
            "Meno domande: `xargs` su file elencati conta come lettura.",
            "Glut mostra nel piè di pagina quando c'è una versione più nuova (`/update`), e una volta le novità \
             (`/news`).",
        ],
        es: &[
            "Los agentes trabajan juntos: ven quién más trabaja y dónde (⌃X T, la pestaña Equipo), se piden ayuda y \
             reciben la respuesta.",
            "Un líder inicia un pequeño equipo de ayudantes — cada uno en el sandbox, ninguno con más derechos que el \
             líder — y toma su trabajo con `take_work`, juzgado como sus propios cambios.",
            "Menos preguntas: `xargs` sobre archivos listados cuenta como lectura.",
            "Glut muestra en el pie cuando hay una versión más nueva (`/update`), y una vez lo que es nuevo (`/news`).",
        ],
        zh: &[
            "智能体协同工作：它们能看到还有谁在工作、在哪里工作（⌃X T，团队标签页），互相请求并收到回答。",
            "负责人可以启动一个小助手团队——每个都在沙盒中，权限都不超过负责人——并用 `take_work` 接收它们的成果，像自己的修改一样接受审查。",
            "更少的询问：对列出的文件使用 `xargs` 算作读取。",
            "有新版本时 Glut 会在底栏提示（`/update`），并展示一次新内容（`/news`）。",
        ],
        ja: &[
            "エージェントが協力します。ほかに誰がどこで作業しているかが見え（⌃X T、チームタブ）、互いに依頼して答えを受け取れます。",
            "リーダーは小さなヘルパーチームを起動できます。各ヘルパーはサンドボックス内で動き、リーダー以上の権限は持ちません。成果は \
             `take_work` で取り込み、自分の編集と同じように審査されます。",
            "確認が減りました：列挙したファイルへの `xargs` は読み取りとして扱われます。",
            "新しいバージョンが出るとフッターに表示され（`/update`）、新機能を一度だけ紹介します（`/news`）。",
        ],
        pt: &[
            "Os agentes trabalham juntos: veem quem mais trabalha e onde (⌃X T, a aba Equipe), pedem ajuda uns aos \
             outros e recebem a resposta.",
            "Um líder inicia uma pequena equipe de ajudantes — cada um no sandbox, nenhum com mais direitos que o \
             líder \
             — e traz o trabalho deles com `take_work`, julgado como as próprias edições.",
            "Menos perguntas: `xargs` sobre arquivos listados conta como leitura.",
            "O Glut mostra no rodapé quando há uma versão mais nova (`/update`), e uma vez o que há de novo (`/news`).",
        ],
    },
];

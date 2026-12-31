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
        version: "0.7.0",
        en: &[
            "`/team` puts a team on your task: one session leads, others build, review and doubt, each on the model \
             you pick. Glut takes the task from a plan you approve through tests, building and checks, and what was \
             checked comes into your folder at the end.",
            "`/goal` works round after round until a goal is reached. A command Glut runs itself shows it, or a \
             critic reads the work: the model that builds never decides that it is done. It stops at your limit.",
            "All agents stand on one page: who waits for you, who works, what each does and costs. With a subagent \
             that is done you can go on yourself, as a session of its own. A command that takes longer than its time \
             goes on in the background instead of being stopped.",
            "With a plugin the model reads PDFs, page by page and on your own machine, and sees a scan as a picture. \
             Diagrams a plugin draws stand in the terminal too now, in Ghostty, kitty, WezTerm and iTerm2.",
            "On macOS commands reach only a short list of the system's services now. So a program with a window, \
             Electron, `mdfind` and a few others no longer work in the sandbox. Glut tells you when that may be why a \
             command failed, and `/sandbox windows on` lets commands open windows.",
        ],
        de: &[
            "`/team` setzt ein Team auf deine Aufgabe: Eine Session leitet, andere entwickeln, prüfen und zweifeln, \
             jede auf dem Modell, das du wählst. Glut bringt die Aufgabe vom Plan, den du annimmst, über Tests, \
             Entwicklung und Prüfungen, und am Ende kommt das Geprüfte in deinen Ordner.",
            "`/goal` arbeitet Runde um Runde, bis ein Ziel erreicht ist. Das zeigt ein Befehl, den Glut selbst \
             ausführt, oder ein Kritiker liest die Arbeit: Nie entscheidet das Modell, das entwickelt, dass es fertig \
             ist. An deinem Limit ist Schluss.",
            "Alle Agenten stehen auf einer Seite: wer auf dich wartet, wer arbeitet, was jeder tut und kostet. Mit \
             einem fertigen Subagenten kannst du selbst weitermachen, als eigene Session. Ein Befehl, der länger \
             braucht als seine Zeit, läuft im Hintergrund weiter, statt abgebrochen zu werden.",
            "Mit einem Plugin liest das Modell PDFs, Seite für Seite und auf deinem eigenen Rechner, und sieht einen \
             Scan als Bild. Diagramme, die ein Plugin zeichnet, stehen jetzt auch im Terminal, in Ghostty, kitty, \
             WezTerm und iTerm2.",
            "Unter macOS erreichen Befehle nur noch eine kurze Liste von Diensten des Systems. Ein Programm mit \
             Fenster, Electron, `mdfind` und einige andere gehen deshalb in der Sandbox nicht mehr. Glut sagt dir, \
             wenn ein Befehl vielleicht daran gescheitert ist, und `/sandbox windows on` erlaubt Befehlen, Fenster zu \
             öffnen.",
        ],
        fr: &[
            "`/team` met une équipe sur votre tâche : une session dirige, d'autres réalisent, relisent et doutent, \
             chacune sur le modèle de votre choix. Glut mène la tâche du plan que vous approuvez aux tests, à la \
             réalisation et aux vérifications, et ce qui a été vérifié arrive à la fin dans votre dossier.",
            "`/goal` travaille tour après tour jusqu'à ce qu'un objectif soit atteint. Une commande que Glut exécute \
             lui-même le montre, ou un critique lit le travail : le modèle qui réalise ne décide jamais que c'est \
             fini. Glut s'arrête à votre limite.",
            "Tous les agents tiennent sur une page : qui vous attend, qui travaille, ce que chacun fait et coûte. \
             Vous pouvez continuer vous-même avec un sous-agent qui a fini, dans une session à part. Une commande qui \
             dépasse son temps continue en arrière-plan au lieu d'être arrêtée.",
            "Avec un plugin, le modèle lit les PDF, page par page et sur votre propre machine, et voit un scan comme \
             une image. Les diagrammes qu'un plugin dessine s'affichent maintenant aussi dans le terminal, avec \
             Ghostty, kitty, WezTerm et iTerm2.",
            "Sous macOS, les commandes n'atteignent plus qu'une courte liste de services du système. Un programme \
             avec une fenêtre, Electron, `mdfind` et quelques autres ne fonctionnent donc plus dans le bac à sable. \
             Glut vous dit quand c'est peut-être la cause d'un échec, et `/sandbox windows on` permet aux commandes \
             d'ouvrir des fenêtres.",
        ],
        it: &[
            "`/team` mette una squadra sul tuo compito: una sessione guida, altre sviluppano, rivedono e dubitano, \
             ognuna sul modello che scegli. Glut porta il compito dal piano che approvi ai test, allo sviluppo e ai \
             controlli, e alla fine ciò che è stato controllato arriva nella tua cartella.",
            "`/goal` lavora giro dopo giro finché un obiettivo non è raggiunto. Lo mostra un comando che Glut esegue \
             da sé, oppure un critico legge il lavoro: il modello che sviluppa non decide mai di aver finito. Al tuo \
             limite si ferma.",
            "Tutti gli agenti stanno su una pagina: chi ti aspetta, chi lavora, che cosa fa e quanto costa ciascuno. \
             Con un subagente che ha finito puoi continuare tu, in una sessione a sé. Un comando che supera il suo \
             tempo continua in background invece di essere fermato.",
            "Con un plugin il modello legge i PDF, pagina per pagina e sul tuo computer, e vede una scansione come \
             immagine. I diagrammi disegnati da un plugin appaiono ora anche nel terminale, in Ghostty, kitty, \
             WezTerm e iTerm2.",
            "Su macOS i comandi raggiungono ormai solo un breve elenco di servizi del sistema. Un programma con una \
             finestra, Electron, `mdfind` e pochi altri quindi non funzionano più nella sandbox. Glut ti dice quando \
             un comando forse è fallito per questo, e `/sandbox windows on` permette ai comandi di aprire finestre.",
        ],
        es: &[
            "`/team` pone un equipo en tu tarea: una sesión dirige, otras desarrollan, revisan y dudan, cada una con \
             el modelo que elijas. Glut lleva la tarea desde el plan que apruebas por las pruebas, el desarrollo y \
             las comprobaciones, y al final lo comprobado llega a tu carpeta.",
            "`/goal` trabaja ronda tras ronda hasta alcanzar un objetivo. Lo muestra un comando que Glut ejecuta por \
             sí mismo, o un crítico lee el trabajo: el modelo que desarrolla nunca decide que ha terminado. Se \
             detiene en tu límite.",
            "Todos los agentes están en una página: quién te espera, quién trabaja, qué hace y cuánto cuesta cada \
             uno. Con un subagente que ha terminado puedes seguir tú, en una sesión propia. Un comando que supera su \
             tiempo sigue en segundo plano en lugar de detenerse.",
            "Con un plugin el modelo lee archivos PDF, página por página y en tu propio equipo, y ve un escaneo como \
             imagen. Los diagramas que dibuja un plugin aparecen ahora también en el terminal, en Ghostty, kitty, \
             WezTerm e iTerm2.",
            "En macOS los comandos solo llegan ya a una lista corta de servicios del sistema. Por eso un programa con \
             ventana, Electron, `mdfind` y algunos más ya no funcionan en el sandbox. Glut te dice cuándo un comando \
             quizá falló por eso, y `/sandbox windows on` permite a los comandos abrir ventanas.",
        ],
        zh: &[
            "`/team` 为你的任务组建一个团队：一个会话负责带领，其他成员开发、审查和质疑，每个成员使用你选择的模型。\
             Glut 带着任务从你批准的计划开始，经过测试、开发和检查，最后把检查过的成果放进你的文件夹。",
            "`/goal` 一轮接一轮地工作，直到达到目标。由 Glut 自己运行的命令来证明，或由评论者阅读成果：负责开发的模\
             型从不自己决定已经完成。到达你的上限就会停止。",
            "所有代理都在一个页面上：谁在等你，谁在工作，每个代理在做什么、花费多少。已完成的子代理可以由你接着用，\
             作为一个单独的会话。超过时限的命令会转到后台继续运行，而不是被停止。",
            "装上插件后，模型可以在你自己的电脑上逐页阅读 PDF，并把扫描页当作图片查看。插件绘制的图表现在也能显示在\
             终端里：Ghostty、kitty、WezTerm 和 iTerm2。",
            "在 macOS 上，命令现在只能使用一份简短清单中的系统服务。因此带窗口的程序、Electron、`mdfind` 和少数其他\
             程序在沙箱中不再可用。命令可能因此失败时，Glut 会告诉你；`/sandbox windows on` 可允许命令打开窗口。",
        ],
        ja: &[
            "`/team` はあなたのタスクにチームを組みます。一つのセッションがリーダーになり、ほかのメンバーが開発、レ\
             ビュー、批評を、それぞれあなたが選んだモデルで行います。Glut は、あなたが承認した計画からテスト、開発\
             、確認へとタスクを進め、最後に確認済みの成果をあなたのフォルダーに入れます。",
            "`/goal` は目標を達成するまでラウンドを重ねて作業します。達成したかどうかは、Glut 自身が実行するコマン\
             ドが示すか、批評役が成果を読んで判断します。開発したモデルが自分で完了を決めることはありません。あなた\
             が決めた上限で止まります。",
            "すべてのエージェントが一つのページに並びます。誰があなたを待ち、誰が働き、それぞれが何をしていくらかか\
             ったかが分かります。終わったサブエージェントとは、独立したセッションとしてあなた自身が続けられます。制\
             限時間を超えたコマンドは、止められずにバックグラウンドで続きます。",
            "プラグインを入れると、モデルが PDF をあなたのコンピューター上で 1 ページずつ読み、スキャンは画像として\
             見ます。プラグインが描く図は、ターミナル（Ghostty、kitty、WezTerm、iTerm2）にも表示されるようになりま\
             した。",
            "macOS では、コマンドが使えるシステムのサービスは短い一覧のものだけになりました。そのため、ウィンドウを\
             持つプログラム、Electron、`mdfind` などはサンドボックスの中では動きません。コマンドの失敗がそのせいか\
             もしれないときは Glut が知らせます。`/sandbox windows on` でコマンドがウィンドウを開けるようになります\
             。",
        ],
        pt: &[
            "`/team` coloca uma equipe na sua tarefa: uma sessão lidera, outras desenvolvem, revisam e duvidam, cada \
             uma no modelo que você escolher. O Glut leva a tarefa do plano que você aprova pelos testes, pelo \
             desenvolvimento e pelas verificações, e no fim o que foi verificado chega à sua pasta.",
            "`/goal` trabalha rodada após rodada até alcançar um objetivo. Quem mostra isso é um comando que o \
             próprio Glut executa, ou um crítico lê o trabalho: o modelo que desenvolve nunca decide que terminou. No \
             seu limite, ele para.",
            "Todos os agentes ficam em uma página: quem espera por você, quem trabalha, o que cada um faz e quanto \
             custa. Com um subagente que terminou, você mesmo pode continuar, em uma sessão própria. Um comando que \
             passa do seu tempo continua em segundo plano em vez de ser interrompido.",
            "Com um plugin, o modelo lê PDFs, página por página e no seu próprio computador, e vê uma digitalização \
             como imagem. Os diagramas que um plugin desenha agora aparecem também no terminal, no Ghostty, kitty, \
             WezTerm e iTerm2.",
            "No macOS, os comandos agora só alcançam uma lista curta de serviços do sistema. Por isso, um programa \
             com janela, o Electron, o `mdfind` e alguns outros não funcionam mais na sandbox. O Glut avisa quando um \
             comando talvez tenha falhado por isso, e `/sandbox windows on` permite que os comandos abram janelas.",
        ],
    },
    Entry {
        version: "0.6.2",
        en: &[
            "A security release for macOS — please update. A command could have the system's own services act for it, \
             outside the sandbox: start an app it had just written, change another program's settings, or send a file \
             to any host past the network gate. These ways are shut now; on Linux and Windows they were not open.",
            "On macOS a command could type into your terminal, and so answer a question of Glut's. And it could use \
             what you had allowed your terminal: microphone, camera, clipboard, calendars, contacts and photos. Both \
             are shut now. What is left: if your terminal may record the screen, or has Accessibility or Input \
             Monitoring, a command may still make use of that. Glut needs none of the three.",
            "So on macOS `pbcopy`, `pbpaste` and `screencapture` run only outside the sandbox now, where you are \
             asked. The same goes for tests that show a page in WebKit. A hook that uses the clipboard or `/dev/tty`, \
             to ring the bell for example, no longer works.",
        ],
        de: &[
            "Eine Sicherheitsversion für macOS — bitte aktualisieren. Ein Befehl konnte Dienste des Systems für sich \
             handeln lassen, außerhalb der Sandbox: eine App starten, die er gerade geschrieben hatte, die \
             Einstellungen eines anderen Programms ändern oder eine Datei an der Netzkontrolle vorbei an einen \
             beliebigen Server schicken. Diese Wege sind jetzt zu; unter Linux und Windows standen sie nicht offen.",
            "Unter macOS konnte ein Befehl in dein Terminal tippen und so eine Frage von Glut beantworten. Außerdem \
             konnte er nutzen, was du deinem Terminal erlaubt hattest: Mikrofon, Kamera, Zwischenablage, Kalender, \
             Kontakte und Fotos. Beides ist jetzt gesperrt. Was bleibt: Darf dein Terminal den Bildschirm aufnehmen \
             oder hat es die Rechte „Bedienungshilfen“ oder „Eingabeüberwachung“, kann ein Befehl das womöglich noch \
             nutzen. Glut braucht keines der drei.",
            "Deshalb laufen `pbcopy`, `pbpaste` und `screencapture` unter macOS nur noch außerhalb der Sandbox, wo du \
             gefragt wirst. Dasselbe gilt für Tests, die eine Seite in WebKit zeigen. Ein Hook, der die \
             Zwischenablage oder `/dev/tty` nutzt, etwa für den Signalton, funktioniert nicht mehr.",
        ],
        fr: &[
            "Une version de sécurité pour macOS — mettez à jour, s'il vous plaît. Une commande pouvait faire agir les \
             services du système à sa place, hors du bac à sable : lancer une application qu'elle venait d'écrire, \
             changer les réglages d'un autre programme ou envoyer un fichier à n'importe quel serveur sans passer par \
             le contrôle du réseau. Ces voies sont fermées ; sous Linux et Windows, elles n'étaient pas ouvertes.",
            "Sous macOS, une commande pouvait taper dans votre terminal, et donc répondre à une question de Glut. \
             Elle pouvait aussi utiliser ce que vous aviez permis à votre terminal : micro, caméra, presse-papiers, \
             calendriers, contacts et photos. Dans les deux cas, c'est désormais bloqué. Ce qui reste : si votre \
             terminal peut enregistrer l'écran, ou dispose des autorisations « Accessibilité » ou « Surveillance de \
             l'entrée », une commande peut encore en profiter. Glut n'a besoin d'aucune des trois.",
            "Sous macOS, `pbcopy`, `pbpaste` et `screencapture` ne s'exécutent donc plus que hors du bac à sable, où \
             l'on vous demande votre accord. Il en va de même des tests qui affichent une page dans WebKit. Un hook \
             qui utilise le presse-papiers ou `/dev/tty`, par exemple pour la sonnerie, ne fonctionne plus.",
        ],
        it: &[
            "Una versione di sicurezza per macOS — aggiorna, per favore. Un comando poteva far agire al suo posto i \
             servizi del sistema, fuori dalla sandbox: avviare un'app che aveva appena scritto, cambiare le \
             impostazioni di un altro programma o inviare un file a qualsiasi server aggirando il controllo della \
             rete. Queste vie ora sono chiuse; su Linux e Windows non erano aperte.",
            "Su macOS un comando poteva scrivere nel tuo terminale, e quindi rispondere a una domanda di Glut. Poteva \
             anche usare ciò che avevi permesso al tuo terminale: microfono, fotocamera, appunti, calendari, contatti \
             e foto. Ora entrambe le cose sono chiuse. Resta questo: se il tuo terminale può registrare lo schermo, o \
             ha i permessi «Accessibilità» o «Monitoraggio input», un comando può ancora servirsene. A Glut non serve \
             nessuno dei tre.",
            "Perciò su macOS `pbcopy`, `pbpaste` e `screencapture` vengono eseguiti solo fuori dalla sandbox, dove ti \
             viene chiesto. Lo stesso vale per i test che mostrano una pagina in WebKit. Un hook che usa gli appunti \
             o `/dev/tty`, per esempio per il segnale acustico, non funziona più.",
        ],
        es: &[
            "Una versión de seguridad para macOS: actualiza, por favor. Un comando podía hacer que los servicios del \
             sistema actuaran por él, fuera del sandbox: abrir una aplicación que acababa de escribir, cambiar los \
             ajustes de otro programa o enviar un archivo a cualquier servidor sin pasar por el control de red. Esas \
             vías ya están cerradas; en Linux y Windows no estaban abiertas.",
            "En macOS, un comando podía escribir en tu terminal y responder así a una pregunta de Glut. También podía \
             usar lo que habías permitido a tu terminal: micrófono, cámara, portapapeles, calendarios, contactos y \
             fotos. Ambas cosas están ya bloqueadas. Lo que queda: si tu terminal puede grabar la pantalla, o tiene \
             los permisos «Accesibilidad» o «Monitorización de los dispositivos de entrada», un comando aún puede \
             aprovecharlo. Glut no necesita ninguno de los tres.",
            "Por eso, en macOS, `pbcopy`, `pbpaste` y `screencapture` solo se ejecutan fuera del sandbox, donde se te \
             pregunta. Lo mismo vale para las pruebas que muestran una página en WebKit. Un hook que use el \
             portapapeles o `/dev/tty`, por ejemplo para el pitido, ya no funciona.",
        ],
        zh: &[
            "macOS 安全更新，请尽快升级。以前，命令可以让系统自带的服务在沙箱之外替它做事：启动它刚写好的应用、修改其他程序的设置，或绕过网络管控把文件发送到任意服务器。这些途径现已关闭；Linux 和 Windows 上本来就不通。",
            "以前在 macOS 上，命令可以向你的终端输入内容，从而替你回答 Glut 的提问；还可以使用你授予终端的权限：麦克风、摄像头、剪贴板、日历、通讯录和照片。现在两者均已禁止。仍需注意：如果你的终端拥有“录屏”“辅助功能”或“输入监控”权限，命令仍可能利用它们。Glut 不需要这三项权限。",
            "因此，在 macOS 上，`pbcopy`、`pbpaste` 和 `screencapture` 只能在沙箱之外运行，并且会先询问你。在 WebKit 中显示页面的测试也是如此。使用剪贴板或 `/dev/tty`（例如用来响铃）的 Hook 将无法再正常工作。",
        ],
        ja: &[
            "macOS 向けのセキュリティ更新です。アップデートしてください。コマンドがシステムのサービスに、サンドボックスの外で代わりに動作させることができました。書いたばかりのアプリの起動、ほかのプログラムの設定の変更、ネットワークの制御をすり抜けた、任意のサーバーへのファイル送信です。これらの抜け道をふさぎました。Linux と Windows では、もともと開いていませんでした。",
            "macOS では、コマンドがあなたのターミナルに文字を入力し、Glut の質問に答えることができました。また、ターミナルに許可したマイク、カメラ、クリップボード、カレンダー、連絡先、写真も使えました。どちらもふさぎました。ただし、ターミナルに画面収録、アクセシビリティ、入力監視のいずれかを許可している場合、コマンドがそれを使える可能性は残ります。Glut にはどれも必要ありません。",
            "そのため macOS では、`pbcopy`、`pbpaste`、`screencapture` はサンドボックスの外でだけ動き、その前に確認があります。WebKit でページを表示するテストも同じです。クリップボードや `/dev/tty`（ベルを鳴らすなど）を使う Hook は動かなくなります。",
        ],
        pt: &[
            "Uma versão de segurança para o macOS — atualize, por favor. Um comando podia fazer os serviços do \
             sistema agirem por ele, fora da sandbox: abrir um aplicativo que tinha acabado de escrever, mudar os \
             ajustes de outro programa ou enviar um arquivo a qualquer servidor sem passar pelo controle de rede. \
             Esses caminhos agora estão fechados; no Linux e no Windows, não estavam abertos.",
            "No macOS, um comando podia digitar no seu terminal e, assim, responder a uma pergunta do Glut. Também \
             podia usar o que você tinha permitido ao seu terminal: microfone, câmera, área de transferência, \
             calendários, contatos e fotos. As duas coisas agora estão bloqueadas. O que resta: se o seu terminal \
             pode gravar a tela, ou tem as permissões “Acessibilidade” ou “Monitoração de Entrada”, um comando ainda \
             pode se aproveitar disso. O Glut não precisa de nenhuma das três.",
            "Por isso, no macOS, `pbcopy`, `pbpaste` e `screencapture` só rodam fora da sandbox, onde você é \
             consultado. O mesmo vale para testes que mostram uma página no WebKit. Um hook que usa a área de \
             transferência ou `/dev/tty`, por exemplo para tocar o sino, não funciona mais.",
        ],
    },
    Entry {
        version: "0.6.1",
        en: &[
            "A security release — please update. A command could move a `.env` into a folder like `target/` or \
             `node_modules/`, where Glut hardly looks for one, and the next command could read it there. Glut now \
             remembers such a file for as long as it runs.",
            "A `.env` in a repository that pip installed into `.venv/src` was not closed to commands. It is now, on \
             macOS, Linux and Windows.",
            "Before a session's worktree goes, the terminal names the files that git ignores, such as a filled-in \
             configuration, and asks once more where the worktree holds nothing else. The window already did.",
        ],
        de: &[
            "Eine Sicherheitsversion — bitte aktualisieren. Ein Befehl konnte eine `.env` in einen Ordner wie \
             `target/` oder `node_modules/` verschieben, in dem Glut kaum danach sucht, und der nächste Befehl konnte \
             sie dort lesen. Glut merkt sich eine solche Datei jetzt, solange es läuft.",
            "Eine `.env` in einem Repository, das pip nach `.venv/src` installiert hat, war für Befehle nicht \
             gesperrt. Jetzt ist sie es, auf macOS, Linux und Windows.",
            "Bevor der Worktree einer Session verschwindet, nennt das Terminal die Dateien, die Git ignoriert, etwa \
             eine ausgefüllte Konfiguration, und fragt noch einmal nach, wenn sonst nichts darin liegt. Das Fenster \
             konnte das schon.",
        ],
        fr: &[
            "Une version de sécurité — mettez à jour, s'il vous plaît. Une commande pouvait déplacer un `.env` dans \
             un dossier comme `target/` ou `node_modules/`, où Glut n'en cherche guère, et la commande suivante \
             pouvait l'y lire. Glut se souvient désormais d'un tel fichier tant qu'il tourne.",
            "Un `.env` dans un dépôt que pip a installé dans `.venv/src` n'était pas fermé aux commandes. Il l'est \
             maintenant, sur macOS, Linux et Windows.",
            "Avant que le worktree d'une session disparaisse, le terminal nomme les fichiers que Git ignore, comme \
             une configuration remplie, et redemande quand le worktree ne contient rien d'autre. La fenêtre le \
             faisait déjà.",
        ],
        it: &[
            "Una versione di sicurezza — aggiorna, per favore. Un comando poteva spostare un `.env` in una cartella \
             come `target/` o `node_modules/`, dove Glut quasi non ne cerca, e il comando successivo poteva leggerlo \
             lì. Ora Glut ricorda un file del genere finché è in esecuzione.",
            "Un `.env` in un repository installato da pip in `.venv/src` non era chiuso ai comandi. Ora lo è, su \
             macOS, Linux e Windows.",
            "Prima che il worktree di una sessione sparisca, il terminale nomina i file che Git ignora, come una \
             configurazione compilata, e chiede ancora una volta se il worktree non contiene altro. La finestra lo \
             faceva già.",
        ],
        es: &[
            "Una versión de seguridad: actualiza, por favor. Un comando podía mover un `.env` a una carpeta como \
             `target/` o `node_modules/`, donde Glut apenas los busca, y el comando siguiente podía leerlo allí. \
             Ahora Glut recuerda ese archivo mientras esté en marcha.",
            "Un `.env` en un repositorio que pip instaló en `.venv/src` no estaba cerrado a los comandos. Ahora lo \
             está, en macOS, Linux y Windows.",
            "Antes de que desaparezca el worktree de una sesión, el terminal nombra los archivos que Git ignora, como \
             una configuración ya rellenada, y vuelve a preguntar si el worktree no contiene nada más. La ventana ya \
             lo hacía.",
        ],
        zh: &[
            "安全更新，请尽快升级。命令可以把 `.env` 移到 `target/` 或 `node_modules/` 这类 Glut 几乎不会查找它的文件夹里，下一个命令就能在那里读到它。现在，Glut 在运行期间会一直记住这样的文件。",
            "pip 安装到 `.venv/src` 的仓库里的 `.env`，以前没有对命令关闭。现在在 macOS、Linux 和 Windows 上都已关闭。",
            "会话的 worktree 被删除之前，终端会列出 Git 忽略的文件（例如填写好的配置）；如果 worktree 里没有别的内容，还会再问一次。窗口版本来就会这样做。",
        ],
        ja: &[
            "セキュリティ更新です。アップデートしてください。コマンドが `.env` を `target/` や `node_modules/` のような、Glut がほとんど探さないフォルダーに移すと、次のコマンドがそこで読めました。Glut は動いているあいだ、そのようなファイルを覚えておくようになりました。",
            "pip が `.venv/src` にインストールしたリポジトリの `.env` は、コマンドに対して閉じていませんでした。macOS、Linux、Windows のいずれでも閉じるようになりました。",
            "セッションの worktree が消える前に、記入済みの設定など Git が無視するファイルをターミナルが示し、worktree にほかに何もなければもう一度確認します。ウィンドウでは以前からそうでした。",
        ],
        pt: &[
            "Uma versão de segurança — atualize, por favor. Um comando podia mover um `.env` para uma pasta como \
             `target/` ou `node_modules/`, onde o Glut quase não procura, e o comando seguinte podia lê-lo ali. Agora \
             o Glut se lembra desse arquivo enquanto estiver rodando.",
            "Um `.env` em um repositório que o pip instalou em `.venv/src` não estava fechado aos comandos. Agora \
             está, no macOS, no Linux e no Windows.",
            "Antes que o worktree de uma sessão suma, o terminal nomeia os arquivos que o Git ignora, como uma \
             configuração já preenchida, e pergunta mais uma vez se o worktree não tem mais nada. A janela já fazia \
             isso.",
        ],
    },
    Entry {
        version: "0.6.0",
        en: &[
            "Glut has a window: a program of its own for macOS, Linux and Windows 11 (there as a preview), beside the \
             terminal. It works on the same sessions, providers and settings, and holds commands in the same sandbox.",
            "All your projects and sessions stand in one panel. Up to seven sessions work side by side, a sign says \
             which one waits for you, and what Glut asks stands on a card with the change it is about.",
            "What Glut changed has a page of its own: go through it file by file, send a part back, or write a \
             comment under it. A path in an answer opens the file beside the conversation. Draw an arrow or a frame \
             on a picture to show what you mean.",
            "Several models work together in it, too: agents that write to each other, helpers in copies of your \
             repository, the arena, loops and schedules.",
            "A plugin can draw: with one for Mermaid, a diagram in an answer stands there as a picture, in the \
             window's colours.",
        ],
        de: &[
            "Glut hat ein Fenster: ein eigenes Programm für macOS, Linux und Windows 11 (dort als Vorschau), neben \
             dem Terminal. Es arbeitet mit denselben Sessions, Providern und Einstellungen und hält Befehle in \
             derselben Sandbox.",
            "Alle deine Projekte und Sessions stehen in einer Leiste. Bis zu sieben Sessions arbeiten nebeneinander, \
             ein Zeichen sagt, welche auf dich wartet, und was Glut fragt, steht auf einer Karte mit der Änderung, um \
             die es geht.",
            "Was Glut geändert hat, hat eine eigene Seite: Geh es Datei für Datei durch, schick ein Stück zurück oder \
             schreib einen Kommentar darunter. Ein Pfad in einer Antwort öffnet die Datei neben dem Gespräch. Auf ein \
             Bild kannst du einen Pfeil oder Rahmen zeichnen und so zeigen, was du meinst.",
            "Auch dort arbeiten mehrere Modelle zusammen: Agenten, die sich schreiben, Helfer in Kopien deines \
             Repositorys, die Arena, Schleifen und Zeitpläne.",
            "Ein Plugin kann zeichnen: Mit dem für Mermaid steht ein Diagramm in einer Antwort als Bild da, in den \
             Farben des Fensters.",
        ],
        fr: &[
            "Glut a une fenêtre : un programme à part entière pour macOS, Linux et Windows 11 (là en aperçu), à côté \
             du terminal. Il utilise les mêmes sessions, fournisseurs et réglages, et garde les commandes dans le \
             même bac à sable.",
            "Tous vos projets et toutes vos sessions tiennent dans un panneau. Jusqu'à sept sessions travaillent côte \
             à côte, un signe indique celle qui vous attend, et ce que Glut demande figure sur une carte avec la \
             modification concernée.",
            "Ce que Glut a modifié a sa propre page : parcourez-la fichier par fichier, renvoyez un passage ou \
             écrivez un commentaire dessous. Un chemin dans une réponse ouvre le fichier à côté de la conversation. \
             Dessinez une flèche ou un cadre sur une image pour montrer ce que vous voulez dire.",
            "Plusieurs modèles y travaillent aussi ensemble : des agents qui s'écrivent, des assistants dans des \
             copies de votre dépôt, l'arène, les boucles et les planifications.",
            "Un plugin peut dessiner : avec celui pour Mermaid, un diagramme dans une réponse apparaît comme une \
             image, aux couleurs de la fenêtre.",
        ],
        it: &[
            "Glut ha una finestra: un programma a sé per macOS, Linux e Windows 11 (lì in anteprima), accanto al \
             terminale. Usa le stesse sessioni, gli stessi provider e le stesse impostazioni, e tiene i comandi nella \
             stessa sandbox.",
            "Tutti i tuoi progetti e le tue sessioni stanno in un pannello. Fino a sette sessioni lavorano fianco a \
             fianco, un segno dice quale ti aspetta, e ciò che Glut chiede sta su una scheda con la modifica di cui \
             si tratta.",
            "Ciò che Glut ha modificato ha una pagina propria: scorrila file per file, rimanda indietro una parte o \
             scrivi un commento sotto. Un percorso in una risposta apre il file accanto alla conversazione. Disegna \
             una freccia o un riquadro su un'immagine per mostrare che cosa intendi.",
            "Anche lì più modelli lavorano insieme: agenti che si scrivono, aiutanti in copie del tuo repository, \
             l'arena, i cicli e le pianificazioni.",
            "Un plugin può disegnare: con quello per Mermaid un diagramma in una risposta appare come immagine, nei \
             colori della finestra.",
        ],
        es: &[
            "Glut tiene una ventana: un programa propio para macOS, Linux y Windows 11 (allí como vista previa), \
             junto al terminal. Usa las mismas sesiones, los mismos proveedores y ajustes, y mantiene los comandos en \
             el mismo sandbox.",
            "Todos tus proyectos y sesiones están en un panel. Hasta siete sesiones trabajan una junto a otra, una \
             señal dice cuál te espera, y lo que Glut pregunta aparece en una tarjeta con el cambio del que se trata.",
            "Lo que Glut cambió tiene su propia página: recórrelo archivo por archivo, devuelve una parte o escribe \
             un comentario debajo. Una ruta en una respuesta abre el archivo junto a la conversación. Dibuja una \
             flecha o un marco sobre una imagen para mostrar a qué te refieres.",
            "También ahí varios modelos trabajan juntos: agentes que se escriben, ayudantes en copias de tu \
             repositorio, la arena, los bucles y las programaciones.",
            "Un plugin puede dibujar: con el de Mermaid, un diagrama en una respuesta aparece como imagen, en los \
             colores de la ventana.",
        ],
        zh: &[
            "Glut 有了窗口：一个独立的程序，适用于 macOS、Linux 和 Windows 11（后者为预览版），与终端并存。它使用相同\
             的会话、提供商和设置，命令也在同一个沙箱中运行。",
            "所有项目和会话都在一个面板里。最多七个会话并排工作，标记会告诉你哪一个在等你；Glut 的提问显示在卡片上，\
             并附上相关的改动。",
            "Glut 的改动有单独的页面：逐个文件查看，退回其中一部分，或在下面写评论。回答中的路径会在对话旁边打开文件\
             。还可以在图片上画箭头或方框，指出你的意思。",
            "多个模型也能在窗口里协作：互相写信的代理、在仓库副本中工作的助手、竞技场、循环和定时计划。",
            "插件可以画图：装上 Mermaid 插件后，回答中的图表会以图片显示，并使用窗口的配色。",
        ],
        ja: &[
            "Glut にウィンドウができました。macOS、Linux、Windows 11（プレビュー版）向けの独立したプログラムで、ター\
             ミナルと並んで使えます。同じセッション、プロバイダー、設定を使い、コマンドも同じサンドボックスの中で動き\
             ます。",
            "すべてのプロジェクトとセッションが一つのパネルに並びます。最大七つのセッションが並んで動き、どれがあなた\
             を待っているかは印で分かります。Glut の質問は、対象の変更と一緒にカードに表示されます。",
            "Glut が変更した内容には専用のページがあります。ファイルごとに確認し、一部を戻したり、下にコメントを書い\
             たりできます。回答の中のパスは、会話の横にそのファイルを開きます。画像に矢印や枠を描いて、伝えたい場所を\
             示すこともできます。",
            "複数のモデルもウィンドウで協力します。互いに書き合うエージェント、リポジトリのコピーで働くヘルパー、アリ\
             ーナ、ループ、スケジュールです。",
            "プラグインが図を描けます。Mermaid 用のプラグインを入れると、回答の中の図がウィンドウの色で画像として表示\
             されます。",
        ],
        pt: &[
            "O Glut tem uma janela: um programa próprio para macOS, Linux e Windows 11 (lá como prévia), ao lado do \
             terminal. Usa as mesmas sessões, os mesmos provedores e configurações, e mantém os comandos na mesma \
             sandbox.",
            "Todos os seus projetos e sessões ficam em um painel. Até sete sessões trabalham lado a lado, um sinal \
             diz qual espera por você, e o que o Glut pergunta aparece em um cartão com a alteração em questão.",
            "O que o Glut alterou tem uma página própria: percorra arquivo por arquivo, devolva um trecho ou escreva \
             um comentário embaixo. Um caminho em uma resposta abre o arquivo ao lado da conversa. Desenhe uma seta \
             ou uma moldura em uma imagem para mostrar o que você quer dizer.",
            "Ali também vários modelos trabalham juntos: agentes que escrevem uns aos outros, ajudantes em cópias do \
             seu repositório, a arena, os loops e os agendamentos.",
            "Um plugin pode desenhar: com o do Mermaid, um diagrama em uma resposta aparece como imagem, nas cores da \
             janela.",
        ],
    },
    Entry {
        version: "0.5.0",
        en: &[
            "Glut runs on Windows 11, as a preview: the terminal and `glut run`, on Intel, AMD and ARM. Every command \
             runs in the sandbox Windows itself brings, with the same rules as on macOS and Linux. It needs Windows' \
             updates of September 2026; on Windows 10 Glut runs in WSL2.",
            "On Windows commands run in PowerShell, which Glut reads as closely as a shell on Unix: what only reads \
             runs unasked. Your keys lie in the Credential Manager, your plans in the Task Scheduler.",
            "Go and .NET work inside the sandbox: `go get` and `dotnet add package` keep what they fetch (on macOS \
             .NET needs `/keychain open` for it). On Linux the first `npm install` on a fresh machine goes too, and \
             an edit over several lines finds its place in a file with Windows' line ends.",
            "A path stuck to an option counts as a path: `rg -f/etc/x` is judged by where it leads. Where a picture is \
             shown large, `←` and `→` go through all of the session.",
            "A language server only reads your project now. On Linux, one that a project brings along itself could \
             have left something there that your own `git` runs later.",
        ],
        de: &[
            "Glut läuft auf Windows 11, als Vorschau: das Terminal und `glut run`, auf Intel, AMD und ARM. Jeder \
             Befehl läuft in der Sandbox, die Windows selbst mitbringt, nach denselben Regeln wie auf macOS und Linux. \
             Nötig sind die Windows-Updates vom September 2026; auf Windows 10 läuft Glut in WSL2.",
            "Auf Windows laufen Befehle in PowerShell. Glut liest sie so genau wie eine Shell auf Unix: Was nur liest, \
             läuft ohne Frage. Deine Schlüssel liegen in der Anmeldeinformationsverwaltung, deine Zeitpläne in der \
             Aufgabenplanung.",
            "Go und .NET laufen in der Sandbox: `go get` und `dotnet add package` behalten, was sie laden (auf macOS \
             braucht .NET dafür `/keychain open`). Auf Linux klappt auch das erste `npm install` auf einem frischen \
             Rechner, und eine Änderung über mehrere Zeilen findet ihre Stelle auch in Dateien mit \
             Windows-Zeilenenden.",
            "Ein Pfad, der direkt an einer Option hängt, zählt als Pfad: `rg -f/etc/x` wird danach beurteilt, wohin er \
             führt. Ist ein Bild groß zu sehen, blättern `←` und `→` durch alle Bilder der Session.",
            "Ein Sprachserver liest dein Projekt jetzt nur noch. Auf Linux hätte einer, den ein Projekt selbst \
             mitbringt, dort etwas ablegen können, das dein eigenes `git` später ausführt.",
        ],
        fr: &[
            "Glut fonctionne sous Windows 11, en avant-première : le terminal et `glut run`, sur Intel, AMD et ARM. \
             Chaque commande s'exécute dans le bac à sable de Windows lui-même, avec les mêmes règles que sous macOS \
             et Linux. Il faut les mises à jour Windows de septembre 2026 ; sous Windows 10, Glut tourne dans WSL2.",
            "Sous Windows, les commandes s'exécutent dans PowerShell, que Glut lit aussi précisément qu'un shell Unix \
             : ce qui ne fait que lire passe sans question. Tes clés sont dans le Gestionnaire d'identification, tes \
             tâches planifiées dans le Planificateur de tâches.",
            "Go et .NET fonctionnent dans le bac à sable : `go get` et `dotnet add package` gardent ce qu'ils \
             téléchargent (sur macOS, .NET a besoin de `/keychain open` pour cela). Sous Linux, le premier `npm \
             install` sur une machine neuve réussit aussi, et une modification sur plusieurs lignes trouve sa place \
             dans un fichier aux fins de ligne de Windows.",
            "Un chemin collé à une option compte comme un chemin : `rg -f/etc/x` est jugé selon l'endroit où il mène. \
             Quand une image est affichée en grand, `←` et `→` parcourent toutes celles de la session.",
            "Un serveur de langage ne fait plus que lire ton projet. Sous Linux, celui qu'un projet apporte lui-même \
             aurait pu y laisser quelque chose que ton propre `git` exécute plus tard.",
        ],
        it: &[
            "Glut gira su Windows 11, in anteprima: il terminale e `glut run`, su Intel, AMD e ARM. Ogni comando gira \
             nella sandbox di Windows stesso, con le stesse regole di macOS e Linux. Servono gli aggiornamenti di \
             Windows di settembre 2026; su Windows 10 Glut gira in WSL2.",
            "Su Windows i comandi girano in PowerShell, che Glut legge con la stessa precisione di una shell Unix: ciò \
             che legge soltanto parte senza domande. Le tue chiavi stanno in Gestione credenziali, le tue \
             pianificazioni nell'Utilità di pianificazione.",
            "Go e .NET funzionano nella sandbox: `go get` e `dotnet add package` conservano ciò che scaricano (su \
             macOS a .NET serve `/keychain open`). Su Linux riesce anche il primo `npm install` su una macchina \
             nuova, e una modifica su più righe trova il suo posto in un file con i fine riga di Windows.",
            "Un percorso attaccato a un'opzione conta come percorso: `rg -f/etc/x` è giudicato da dove porta. Quando \
             un'immagine è mostrata in grande, `←` e `→` scorrono tutte quelle della sessione.",
            "Un language server ora legge soltanto il tuo progetto. Su Linux, uno portato dal progetto stesso \
             avrebbe potuto lasciarvi qualcosa che il tuo `git` esegue più tardi.",
        ],
        es: &[
            "Glut funciona en Windows 11, como vista previa: la terminal y `glut run`, en Intel, AMD y ARM. Cada \
             comando se ejecuta en el sandbox del propio Windows, con las mismas reglas que en macOS y Linux. Hacen \
             falta las actualizaciones de Windows de septiembre de 2026; en Windows 10, Glut funciona en WSL2.",
            "En Windows los comandos se ejecutan en PowerShell, que Glut lee con la misma precisión que un shell de \
             Unix: lo que solo lee se ejecuta sin preguntar. Tus claves están en el Administrador de credenciales y \
             tus tareas programadas en el Programador de tareas.",
            "Go y .NET funcionan en el sandbox: `go get` y `dotnet add package` conservan lo que descargan (en macOS, \
             .NET necesita para ello `/keychain open`). En Linux también funciona el primer `npm install` en una \
             máquina nueva, y un cambio de varias líneas encuentra su sitio en un archivo con finales de línea de \
             Windows.",
            "Una ruta pegada a una opción cuenta como ruta: `rg -f/etc/x` se juzga por adonde lleva. Cuando una imagen \
             se ve en grande, `←` y `→` recorren todas las de la sesión.",
            "Un servidor de lenguaje ahora solo lee tu proyecto. En Linux, uno que el propio proyecto trae consigo \
             podría haber dejado allí algo que tu `git` ejecuta más tarde.",
        ],
        pt: &[
            "O Glut roda no Windows 11, como prévia: o terminal e `glut run`, em Intel, AMD e ARM. Cada comando roda \
             na sandbox do próprio Windows, com as mesmas regras do macOS e do Linux. São necessárias as atualizações \
             do Windows de setembro de 2026; no Windows 10, o Glut roda no WSL2.",
            "No Windows os comandos rodam no PowerShell, que o Glut lê com a mesma precisão de um shell Unix: o que só \
             lê roda sem perguntar. Suas chaves ficam no Gerenciador de Credenciais e seus agendamentos no Agendador \
             de Tarefas.",
            "Go e .NET funcionam na sandbox: `go get` e `dotnet add package` guardam o que baixam (no macOS, o .NET \
             precisa de `/keychain open` para isso). No Linux, o primeiro `npm install` numa máquina nova também \
             funciona, e uma alteração de várias linhas encontra seu lugar num arquivo com fins de linha do Windows.",
            "Um caminho colado a uma opção conta como caminho: `rg -f/etc/x` é avaliado pelo lugar aonde leva. Quando \
             uma imagem está em tamanho grande, `←` e `→` percorrem todas as da sessão.",
            "Um servidor de linguagem agora só lê o seu projeto. No Linux, um que o próprio projeto traz consigo \
             poderia ter deixado ali algo que o seu `git` executa mais tarde.",
        ],
        zh: &[
            "Glut 可以在 Windows 11 上运行了（预览版）：终端界面和 `glut run`，支持 Intel、AMD 和 ARM。每条命令都在 Windows \
             自带的沙箱中运行，规则与 macOS 和 Linux 相同。需要 2026 年 9 月的 Windows 更新；在 Windows 10 上请通过 \
             WSL2 使用。",
            "在 Windows 上，命令在 PowerShell 中运行，Glut 对它的分析与 Unix shell 一样细致：只读命令无需询问即可运行。\
             密钥保存在凭据管理器中，定时计划保存在任务计划程序中。",
            "Go 和 .NET 可以在沙箱中使用：`go get` 和 `dotnet add package` 下载的内容\
             会保留下来（在 macOS 上 .NET 需要先执行 `/keychain open`）。在 Linux 上，新\
             机器的第一次 `npm install` 也能成功；跨多行的修改也能在使用 Windows 换行符的文件中找到位\
             置。",
            "紧贴在选项后面的路径也算路径：`rg -f/etc/x` 会按它指向的位置来判断。图片放大显示时，用 `←` 和 `→` \
             可以浏览会话中的所有图片。",
            "语言服务器现在只读取你的项目。在 Linux 上，项目自带的语言服务器原本可能在其中留下一些东西，之后被你自己\
             的 `git` 执行。",
        ],
        ja: &[
            "Glut が Windows 11 で動くようになりました（プレビュー版）。ターミナルと `glut run` が Intel、AMD、ARM で使えます。\
             すべてのコマンドは Windows 自身のサンドボックスの中で、macOS や Linux と同じルールで実行されます。2026 年 9 月の \
             Windows 更新プログラムが必要です。Windows 10 では WSL2 で使えます。",
            "Windows ではコマンドは PowerShell で実行され、Glut はそれを Unix のシェルと同じ細かさで読み取ります。読むだけの\
             コマンドは確認なしで動きます。キーは資格情報マネージャーに、スケジュールはタスク スケジューラに保存されます。",
            "Go と .NET がサンドボックスの中で動きます。`go get` と \
             `dotnet add package` が取得したものは残ります（macOS の .NET には \
             `/keychain open` が必要です）。Linux では、新しいマシンでの最初の \
             `npm install` も成功し、複数行にわたる変更が Windows の改行コードのファイルでも正しい場所\
             に入ります。",
            "オプションに直接つながったパスもパスとして扱われます。`rg -f/etc/x` は行き先で判断されます。画像を大きく表示して\
             いるときは、`←` と `→` でセッションのすべての画像をめくれます。",
            "言語サーバーはプロジェクトを読むだけになりました。Linux では、プロジェクトに含まれる言語サーバーが、あ\
             とであなたの `git` に実行されるものを残せる可能性がありました。",
        ],
    },
    Entry {
        version: "0.4.1",
        en: &[
            "A security release — please update. On macOS a command could put a link in the place of a package \
             cache such as `~/.npm`, and the next session let its commands write wherever that link led. Links \
             there open nothing any more, and Glut tells you when it finds one.",
            "Started from an activated `.venv` or by `npm run`, Glut could run a `git` that a command had put into \
             the project, outside the sandbox. It now takes its own programs, your editor and MCP servers from no \
             folder that commands write.",
            "Kept sessions, plans and loops open their folder only as long as it is still the same one. And a \
             `.env` is closed to commands however it is spelled, `.ENV` too.",
        ],
        de: &[
            "Eine Sicherheitsversion — bitte aktualisieren. Auf macOS konnte ein Befehl einen Paket-Cache wie \
             `~/.npm` durch einen Link ersetzen, und in der nächsten Session durften Befehle dort schreiben, wohin \
             der Link führte. Solche Links öffnen nichts mehr, und Glut sagt dir, wenn es einen findet.",
            "Aus einer aktivierten `.venv` oder über `npm run` gestartet, konnte Glut ein `git` ausführen, das ein \
             Befehl ins Projekt gelegt hatte, außerhalb der Sandbox. Seine eigenen Programme, deinen Editor und \
             MCP-Server nimmt es jetzt aus keinem Ordner mehr, in den Befehle schreiben.",
            "Gespeicherte Sessions, Pläne und Schleifen öffnen ihren Ordner nur, solange es noch derselbe ist. Und \
             eine `.env` ist für Befehle gesperrt, egal wie sie geschrieben ist, auch als `.ENV`.",
        ],
        fr: &[
            "Une version de sécurité — mettez à jour, s'il vous plaît. Sur macOS, une commande pouvait remplacer un \
             cache de paquets comme `~/.npm` par un lien, et la session suivante laissait ses commandes écrire là \
             où ce lien menait. Ces liens n'ouvrent plus rien, et Glut vous prévient s'il en trouve un.",
            "Lancé depuis un `.venv` activé ou par `npm run`, Glut pouvait exécuter un `git` qu'une commande avait \
             placé dans le projet, hors du bac à sable. Il ne prend plus ses propres programmes, votre éditeur ni \
             les serveurs MCP dans un dossier où des commandes écrivent.",
            "Les sessions gardées, les plans et les boucles n'ouvrent leur dossier que s'il est toujours le même. \
             Et un `.env` est fermé aux commandes quelle que soit sa casse, `.ENV` aussi.",
        ],
        it: &[
            "Una versione di sicurezza — aggiorna, per favore. Su macOS un comando poteva sostituire una cache di \
             pacchetti come `~/.npm` con un link, e la sessione successiva lasciava scrivere i suoi comandi dove \
             portava quel link. Questi link non aprono più nulla, e Glut ti avvisa quando ne trova uno.",
            "Avviato da un `.venv` attivato o con `npm run`, Glut poteva eseguire un `git` messo nel progetto da un \
             comando, fuori dalla sandbox. Ora non prende più i propri programmi, il tuo editor e i server MCP da \
             nessuna cartella in cui scrivono i comandi.",
            "Le sessioni salvate, i piani e i cicli aprono la loro cartella solo finché è ancora la stessa. E un \
             `.env` è chiuso ai comandi comunque sia scritto, anche `.ENV`.",
        ],
        es: &[
            "Una versión de seguridad: actualiza, por favor. En macOS, un comando podía sustituir una caché de \
             paquetes como `~/.npm` por un enlace, y la sesión siguiente dejaba que sus comandos escribieran adonde \
             llevara. Esos enlaces ya no abren nada, y Glut te avisa cuando encuentra uno.",
            "Iniciado desde un `.venv` activado o con `npm run`, Glut podía ejecutar un `git` que un comando había \
             puesto en el proyecto, fuera de la sandbox. Ahora no toma sus propios programas, tu editor ni los \
             servidores MCP de ninguna carpeta en la que escriban los comandos.",
            "Las sesiones guardadas, los planes y los bucles abren su carpeta solo mientras siga siendo la misma. Y \
             un `.env` queda cerrado a los comandos se escriba como se escriba, también `.ENV`.",
        ],
        zh: &[
            "安全更新，请尽快升级。在 macOS 上，命令可以把 `~/.npm` 这样的软件包缓存换成一个链接，下一个会话就会允许命令写入该链接指向的位置。这类链接现在不再打开任何位置，Glut 发现时会告诉你。",
            "如果从已激活的 `.venv` 或通过 `npm run` 启动，Glut 可能会在沙箱之外运行命令放进项目里的 `git`。现在，Glut 自己的程序、你的编辑器和 MCP 服务器都不再取自命令可以写入的文件夹。",
            "已保存的会话、计划和循环，只有在文件夹仍是原来那个时才会打开它。`.env` 无论大小写如何（包括 `.ENV`）都对命令关闭。",
        ],
        ja: &[
            "セキュリティ更新です。アップデートしてください。macOS では、コマンドが `~/.npm` のようなパッケージキャッシュをリンクに置き換えることができ、次のセッションのコマンドがそのリンク先に書き込めました。こうしたリンクはもう何も開かず、見つかれば Glut が知らせます。",
            "有効化した `.venv` や `npm run` から起動した場合、コマンドがプロジェクトに置いた `git` を、Glut がサンドボックスの外で実行することがありました。Glut 自身のプログラム、エディター、MCP サーバーを、コマンドが書き込めるフォルダーから取ることはなくなりました。",
            "保存したセッション、プラン、ループは、フォルダーが元のままであるときだけそれを開きます。`.env` は `.ENV` のような書き方でもコマンドに対して閉じています。",
        ],
        pt: &[
            "Uma versão de segurança — atualize, por favor. No macOS, um comando podia trocar um cache de pacotes \
             como `~/.npm` por um link, e a sessão seguinte deixava seus comandos escreverem aonde ele levasse. \
             Esses links não abrem mais nada, e o Glut avisa quando encontra um.",
            "Iniciado de um `.venv` ativado ou pelo `npm run`, o Glut podia executar um `git` que um comando tinha \
             posto no projeto, fora da sandbox. Agora ele não pega mais os próprios programas, o seu editor nem os \
             servidores MCP de nenhuma pasta em que os comandos escrevem.",
            "Sessões salvas, planos e loops só abrem a sua pasta enquanto ela ainda for a mesma. E um `.env` fica \
             fechado aos comandos como quer que seja escrito, também `.ENV`.",
        ],
    },
    Entry {
        version: "0.4.0",
        en: &[
            "Subagents work in the background. Glut hands out the work and goes on with you, and what they find comes \
             back by itself. One that changes files works in a copy of the repository of its own; Glut takes its work \
             over, and your rules judge every file. `⌃X A` shows them all.",
            "A build or a test run left running in the background says so itself when it ends, and Glut goes on with \
             it. Where Glut ends with a question to you, an answer stands grey in the empty field: `⇥` takes it, \
             typing replaces it.",
            "`/spending` shows what the month cost, every session together, and `/spending warn 20` tells you as it \
             nears that sum. `/cache compact on` sums up a long conversation in a pause, before all of it would be \
             read again at full price.",
            "For build servers and benchmarks: `glut run --container` works without asking where a throwaway container \
             is the fence, and `--trajectory` writes the whole run down. A file named by its full path now works at \
             once.",
            "Two gaps in the sandbox are closed, please update. A command could hide a repository deep in `target/` \
             or `node_modules/` that ran a program of its own at your next `git status`. And a `.env` that is only \
             a link to another file now keeps its keys from commands as well.",
        ],
        de: &[
            "Subagenten arbeiten im Hintergrund. Glut verteilt die Arbeit und macht mit dir weiter, und was sie \
             finden, kommt von selbst zurück. Wer Dateien ändert, arbeitet in einer eigenen Kopie des Repositorys; \
             Glut übernimmt die Arbeit, und deine Regeln prüfen jede Datei. `⌃X A` zeigt alle.",
            "Ein Build oder Testlauf im Hintergrund meldet sich selbst, wenn er fertig ist, und Glut macht damit \
             weiter. Endet Glut mit einer Frage an dich, steht eine Antwort grau im leeren Feld: `⇥` übernimmt sie, \
             Tippen ersetzt sie.",
            "`/spending` zeigt, was der Monat gekostet hat, alle Sessions zusammen, und `/spending warn 20` meldet \
             sich, wenn diese Summe näher rückt. `/cache compact on` fasst ein langes Gespräch in einer Pause \
             zusammen, bevor es ganz und zum vollen Preis neu gelesen würde.",
            "Für Build-Server und Benchmarks: `glut run --container` arbeitet ohne Rückfragen, wo ein \
             Wegwerf-Container der Zaun ist, und `--trajectory` schreibt den ganzen Lauf mit. Eine Datei mit vollem \
             Pfad zu nennen klappt jetzt auf Anhieb.",
            "Zwei Lücken in der Sandbox sind geschlossen, bitte aktualisieren. Ein Befehl konnte tief in `target/` \
             oder `node_modules/` ein Repository verstecken, das bei deinem nächsten `git status` ein eigenes \
             Programm startete. Und auch eine `.env`, die nur ein Link auf eine andere Datei ist, hält ihre \
             Schlüssel jetzt von Befehlen fern.",
        ],
        fr: &[
            "Les sous-agents travaillent en arrière-plan. Glut répartit le travail et continue avec vous, et ce \
             qu'ils trouvent revient tout seul. Celui qui modifie des fichiers travaille dans sa propre copie du \
             dépôt ; Glut reprend son travail, et vos règles jugent chaque fichier. `⌃X A` les montre tous.",
            "Un build ou des tests laissés en arrière-plan préviennent eux-mêmes quand ils sont finis, et Glut \
             enchaîne. Quand Glut termine par une question, une réponse apparaît en gris dans le champ vide : `⇥` la \
             reprend, écrire la remplace.",
            "`/spending` montre ce que le mois a coûté, toutes sessions confondues, et `/spending warn 20` prévient \
             quand cette somme approche. `/cache compact on` résume une longue conversation pendant une pause, avant \
             qu'elle ne soit relue en entier au plein tarif.",
            "Pour les serveurs de build et les benchmarks : `glut run --container` travaille sans rien demander là où \
             un conteneur jetable sert de clôture, et `--trajectory` consigne toute l'exécution. Nommer un fichier \
             par son chemin complet marche désormais du premier coup.",
            "Deux failles du bac à sable sont fermées, mettez à jour s'il vous plaît. Une commande pouvait cacher \
             au fond de `target/` ou `node_modules/` un dépôt qui lançait son propre programme à votre prochain \
             `git status`. Et un `.env` qui n'est qu'un lien vers un autre fichier cache désormais aussi ses clés \
             aux commandes.",
        ],
        it: &[
            "I subagenti lavorano in background. Glut distribuisce il lavoro e continua con te, e ciò che trovano \
             torna da solo. Chi modifica file lavora in una propria copia del repository; Glut ne riprende il lavoro \
             e le tue regole giudicano ogni file. `⌃X A` li mostra tutti.",
            "Una build o dei test lasciati in background avvisano da soli quando finiscono, e Glut va avanti da lì. \
             Quando Glut termina con una domanda, una risposta appare in grigio nel campo vuoto: `⇥` la prende, \
             scrivere la sostituisce.",
            "`/spending` mostra quanto è costato il mese, tutte le sessioni insieme, e `/spending warn 20` avvisa \
             quando quella somma si avvicina. `/cache compact on` riassume una lunga conversazione durante una pausa, \
             prima che venga riletta per intero a prezzo pieno.",
            "Per server di build e benchmark: `glut run --container` lavora senza chiedere dove un container usa e \
             getta fa da recinto, e `--trajectory` registra l'intera esecuzione. Indicare un file con il percorso \
             completo ora funziona al primo colpo.",
            "Due falle della sandbox sono chiuse, aggiorna per favore. Un comando poteva nascondere in fondo a \
             `target/` o `node_modules/` un repository che avviava un proprio programma al tuo prossimo `git \
             status`. E anche un `.env` che è solo un link a un altro file ora tiene le sue chiavi lontane dai \
             comandi.",
        ],
        es: &[
            "Los subagentes trabajan en segundo plano. Glut reparte el trabajo y sigue contigo, y lo que encuentran \
             vuelve solo. El que cambia archivos trabaja en su propia copia del repositorio; Glut recoge su trabajo y \
             tus reglas juzgan cada archivo. `⌃X A` los muestra todos.",
            "Un build o unas pruebas dejadas en segundo plano avisan solas cuando terminan, y Glut sigue a partir de \
             ahí. Cuando Glut acaba con una pregunta, aparece una respuesta en gris en el campo vacío: `⇥` la toma, \
             escribir la sustituye.",
            "`/spending` muestra lo que ha costado el mes, todas las sesiones juntas, y `/spending warn 20` avisa \
             cuando esa suma se acerca. `/cache compact on` resume una conversación larga en una pausa, antes de que \
             se vuelva a leer entera a precio completo.",
            "Para servidores de build y benchmarks: `glut run --container` trabaja sin preguntar donde un contenedor \
             desechable hace de valla, y `--trajectory` deja escrita toda la ejecución. Nombrar un archivo por su \
             ruta completa funciona ahora a la primera.",
            "Se cerraron dos fallos del sandbox, actualiza por favor. Un comando podía esconder en el fondo de \
             `target/` o `node_modules/` un repositorio que ejecutaba su propio programa en tu siguiente `git \
             status`. Y un `.env` que solo es un enlace a otro archivo ahora también guarda sus claves de los \
             comandos.",
        ],
        zh: &[
            "子代理在后台工作。Glut 分派任务后继续与你对话，它们的结果会自动送回。需要修改文件的子代理在自己的仓库副本中工作；Glut 接收其成果时，你的规则会逐个文件把关。`⌃X A` 可查看全部子代理。",
            "留在后台的构建或测试结束时会自动告知，Glut 随即接着处理。当 Glut 以提问结尾时，空输入框里会出现灰色的建议回答：按 `⇥` 采用，直接输入则替换。",
            "`/spending` 显示本月所有会话的总花费，`/spending warn 20` 会在接近该金额时提醒你。`/cache compact on` 会在停顿期间总结较长的对话，避免整段内容按全价重新读取。",
            "面向构建服务器和基准测试：在以一次性容器作为隔离边界的环境中，`glut run --container` 无需询问即可工作，`--trajectory` 会记录整个运行过程。用完整路径指定文件现在一次就能成功。",
            "修复了沙箱的两个漏洞，请更新。命令曾可在 `target/` 或 `node_modules/` 深处藏入一个仓库，\
             在你下次执行 `git status` 时运行它自带的程序。另外，仅是指向其他文件的链接的 `.env`，\
             现在同样不会向命令泄露密钥。",
        ],
        ja: &[
            "サブエージェントがバックグラウンドで動きます。Glut は作業を任せたままあなたとの作業を続け、結果は自動で戻ってきます。ファイルを変更するものは専用のリポジトリのコピーで作業し、Glut が成果を取り込むときは、あなたのルールが 1 ファイルずつ判定します。`⌃X A` で一覧できます。",
            "バックグラウンドに残したビルドやテストは、終わると自分で知らせ、Glut がその続きを進めます。Glut が質問で終えたときは、空の入力欄に回答の候補が灰色で表示されます。`⇥` で採用、入力すれば置き換わります。",
            "`/spending` は全セッションを合わせた今月の費用を表示し、`/spending warn 20` はその金額に近づくと知らせます。`/cache compact on` は、長い会話の全体が通常料金で読み直される前に、休止中に要約しておきます。",
            "ビルドサーバーとベンチマーク向けに、使い捨てコンテナーを囲いとする `glut run --container` は確認なしで動き、`--trajectory` は実行の全体を記録します。ファイルをフルパスで指定しても、1 回で通るようになりました。",
            "サンドボックスの 2 つの穴を塞ぎました。更新してください。コマンドが `target/` や `node_modules/` の奥にリポジトリを隠し、\
             次の `git status` で独自のプログラムを動かすことができました。また、別のファイルへのリンクにすぎない `.env` も、\
             コマンドから鍵を守るようになりました。",
        ],
        pt: &[
            "Os subagentes trabalham em segundo plano. O Glut distribui o trabalho e continua com você, e o que eles \
             encontram volta sozinho. Quem altera arquivos trabalha em uma cópia própria do repositório; o Glut \
             assume o trabalho, e as suas regras julgam cada arquivo. `⌃X A` mostra todos.",
            "Um build ou testes deixados em segundo plano avisam sozinhos quando terminam, e o Glut continua a partir \
             daí. Quando o Glut termina com uma pergunta, uma resposta aparece em cinza no campo vazio: `⇥` a aceita, \
             digitar a substitui.",
            "`/spending` mostra quanto o mês custou, todas as sessões juntas, e `/spending warn 20` avisa quando essa \
             soma se aproxima. `/cache compact on` resume uma conversa longa durante uma pausa, antes que ela seja \
             relida inteira pelo preço cheio.",
            "Para servidores de build e benchmarks: `glut run --container` trabalha sem perguntar onde um contêiner \
             descartável é a cerca, e `--trajectory` registra a execução inteira. Indicar um arquivo pelo caminho \
             completo agora funciona de primeira.",
            "Duas falhas da sandbox foram fechadas, atualize por favor. Um comando podia esconder no fundo de \
             `target/` ou `node_modules/` um repositório que executava um programa próprio no seu próximo `git \
             status`. E um `.env` que é só um link para outro arquivo agora também guarda suas chaves dos comandos.",
        ],
    },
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

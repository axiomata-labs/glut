Glut の隣のエディター：プラグイン glut.nvim を入れた Neovim、VS Code（Cursor、Windsurf も）、または Glut 独自のプラグインを入れた JetBrains IDE。

入手先：VS Code とその派生では Axiomata Labs の拡張機能「Glut」（Visual Studio Marketplace または Open VSX：axiomata-labs.glut）、JetBrains IDE では Settings ▸ Plugins ▸ Marketplace で「Glut」、Neovim では github.com/axiomata-labs/glut.nvim。

/ide — Glut がどのエディターに接続しているか、どれが合うか
/ide on — 接続（複数合うときは尋ねる）
/ide off — このセッションで切断

接続中は、あなたのメッセージに開いているファイルと選択範囲が付きます（下に ⧉）。読み取りルールがそのファイルを止めない限りです。モデルは開いているファイルと言語サーバーの診断を尋ねられます。Glut はエディターが持つとおりにバッファを読み（未保存も）、変更についての Gate の質問はエディターにも差分として出ます — 先の答えが有効です。起動時と、ターミナルに戻ったとき、合うエディターがあれば自動で接続します：Glut を起動したもの、なければ Glut のフォルダーを含むもの。フッターの「⧉」が接続中を示します。

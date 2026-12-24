Glut 旁边的编辑器：装了 glut.nvim 插件的 Neovim、VS Code（以及 Cursor、Windsurf），或装有 Glut 自己插件的 JetBrains IDE。

获取方式：在 VS Code 及其衍生版中安装 Axiomata Labs 的扩展「Glut」（Visual Studio Marketplace 或 Open VSX：axiomata-labs.glut）；在 JetBrains IDE 中打开 Settings ▸ Plugins ▸ Marketplace 搜索「Glut」；Neovim 用 github.com/axiomata-labs/glut.nvim。

/ide — Glut 连着哪个编辑器，哪些合适
/ide on — 连接（有多个合适时会询问）
/ide off — 在本次会话中断开

连接后，你的每条消息都会带上当前文件和选区（下方显示 ⧉），只要没有读取规则拦下该文件；模型可以询问打开了哪些文件、语言服务器怎么说；Glut 按编辑器所持的样子读取缓冲区（包括未保存的），关于改动的 gate 询问也会在编辑器中以差异显示 — 以先到的回答为准。启动时以及你回到它的终端时，若有合适的编辑器，Glut 会自动连接：启动 Glut 的那个，否则是文件夹包含 Glut 文件夹的那个。页脚的“⧉”表示已连接。

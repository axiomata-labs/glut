选择 Glut 用来打开文件和输入内容的编辑器。

/editor — 在你的系统上找到的编辑器
/editor <command> — 你自己的命令，`{file}` 和 `{line}` 放在需要的位置

没有 `{file}` 时，文件会添加在末尾。自带窗口的编辑器必须等到文件关闭后才返回（`code --wait`）。/todo open 和 /memory open 也使用它。保存在 `~/.glut/prefs.json` 中。

在编辑器中写消息：⌃X E。无论编辑器如何结束，你保存的内容都算数。如果 Glut 先结束，消息会在 `~/.glut/tmp` 中保留一周。

/editor nvim +{line} {file}

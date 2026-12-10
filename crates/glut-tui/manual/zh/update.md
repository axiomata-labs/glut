Glut 是否每天检查一次新版本并在底栏显示。

/update on — Glut 每天在后台从 `https://glut-ai.com/latest.txt` 读取一次最新版本号；若比当前版本新，底栏会低调地显示（`↑ 0.2.0`）
/update off — Glut 不检查，底栏也不显示

单独输入 /update 会告诉你是否有新版 Glut，并按安装方式给出更新命令（`brew upgrade glut`、`cargo install glut-tui` 或安装脚本）。Glut 从不自行更新，也从不在计划运行、循环的一轮、`glut run`、`glut acp` 或竞技场中检查。保存在 `~/.glut/prefs.json`；在 `~/.glut/settings.json` 中写 `"updateCheck": false` 可关闭（除非 /update 另有设置）。

同一设置也适用于你的插件：Glut 每天在每个插件的来源处检查一次是否有更新的发布版 — 只取清单，只有更新时才取插件本身。不要求更多权限的更新只在你设置了 `glut plugin auto <id> on` 的插件上自动安装（来自文件夹的插件除外）；其余的等待，底栏显示其数量（`↑ 插件：1`），直到 `glut plugin update`。

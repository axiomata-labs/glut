Dein Editor neben Glut: Neovim mit dem Plugin glut.nvim, VS Code (auch Cursor, Windsurf) oder eine JetBrains-IDE mit Gluts eigenem Plugin.

Wo es sie gibt: in VS Code und seinen Ablegern die Erweiterung „Glut“ von Axiomata Labs (Visual Studio Marketplace oder Open VSX: axiomata-labs.glut), in einer JetBrains-IDE Settings ▸ Plugins ▸ Marketplace, „Glut“; für Neovim github.com/axiomata-labs/glut.nvim.

/ide — mit welchem Editor Glut verbunden ist, und welche passen
/ide on — verbinden (fragt, wenn mehrere passen)
/ide off — für diese Session trennen

Verbunden trägt jede deiner Nachrichten die aktive Datei und die Markierung mit (⧉ darunter), solange keine Leseregel die Datei zurückhält; das Modell kann fragen, welche Dateien offen sind und was die Sprachserver sagen; Glut liest einen Buffer so, wie der Editor ihn hält, auch Ungespeichertes, und eine Frage des Gates zu einer Änderung erscheint auch als Diff im Editor — die erste Antwort zählt. Glut verbindet sich selbst, wo ein Editor passt, beim Start und wieder, sobald du in sein Terminal zurückkommst: der, der Glut gestartet hat, sonst der, dessen Ordner Glut's Ordner enthält. "⧉" in der Fußzeile zeigt die Verbindung.

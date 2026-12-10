Se o Glut procura uma vez por dia uma versão mais nova e a mostra no rodapé.

/update on — uma vez por dia, em segundo plano, o Glut lê o número da versão mais nova em `https://glut-ai.com/latest.txt`; se for mais nova que esta, o rodapé a mostra discretamente (`↑ 0.2.0`)
/update off — o Glut não pergunta nada, e o rodapé não mostra nada

/update sozinho diz se há um Glut mais novo e o comando que atualiza este, conforme foi instalado (`brew upgrade glut`, `cargo install glut-tui` ou o script de instalação). O Glut nunca se atualiza sozinho e nunca pergunta na execução de um plano, numa rodada de um loop, em `glut run`, `glut acp` ou na arena. Guardado em `~/.glut/prefs.json`; `"updateCheck": false` em `~/.glut/settings.json` desliga onde /update não disse outra coisa.

A mesma palavra vale para os teus plugins: uma vez por dia o Glut pergunta de onde veio cada um se há uma release mais nova — só o manifesto, o plugin só quando for mais novo. Um que não pede nada mais instala-se sozinho onde disseste `glut plugin auto <id> on` (nunca um de uma pasta); os outros esperam, e o rodapé conta-os (`↑ plugins: 1`) até `glut plugin update`.

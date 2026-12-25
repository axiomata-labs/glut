O que todas as sessões do Glut gastaram este mês, e um aviso antes que seja demais.

/spending — este mês: a soma, os modelos para onde foi, o mês anterior
/spending <month> — outro mês, como 2026-11
/spending warn <usd> — um aviso quando o mês se aproxima desta soma, como 20
/spending warn off — sem aviso

O Glut anota quanto custa cada resposta de um modelo, venha de onde vier: um turno, um subagente, um resumo, `glut run`, um plano que correu de noite. Todas as janelas e terminais desta máquina contam juntos. O que um plano de assinatura paga, ou um modelo sem preço conhecido, aparece em tokens. Os modelos desta máquina ou da sua rede não são contados, a não ser que lhes tenha dado um preço em `settings.json`.

O aviso vem no máximo duas vezes por mês: aos 80 % da soma e quando ela é alcançada. Só avisa e não para nada; para parar uma sessão há `/budget`.

O Glut calcula com os preços da lista do fornecedor. A fatura é do fornecedor: pode diferir um pouco — uma resposta que se para não é contada, embora muitos fornecedores cobrem o que já estava escrito. Conta-se desde a versão que trouxe este comando e só nesta máquina, em `~/.glut/spending`; `glut spending` mostra-o na shell.

Un límite para lo que esta sesión puede costar.

/budget — el límite actual y cuánto de él se ha gastado
/budget <usd> — un límite en dinero, como 2, $2, 2.50 o 2,50
/budget <tokens> — un límite en tokens, como 500k o 5M, para un plan o un modelo sin precio
/budget off — sin límite

El presupuesto cuenta lo que la sesión ha costado desde su inicio — la cifra de la barra inferior — y la barra inferior lo muestra junto al coste (`0,84 $ / 2 $`). Al alcanzarlo, Glut se detiene antes de la siguiente llamada del modelo: la última llamada puede superar un poco el límite. Dice que el presupuesto se ha agotado, cuánto era, y que `/budget <más>` y luego ⏎ continúa. Sin un límite mayor tampoco sale el siguiente mensaje: se queda en la entrada.

Vale siempre el límite más pequeño: el de la sesión, el de un bucle y el de tus ajustes. Los subagentes, `/compact` y `/btw` cuentan en tanto que estén en el coste de la sesión. En un plan o un modelo sin precios conocidos no se cuenta el dinero: `/budget 2` lo dice y cómo indicar tokens.

El límite pertenece a la sesión: se guarda con ella y sigue valiendo tras `/resume`; `/clear` empieza sin límite. Un límite fijado mientras corre un turno vale desde el siguiente mensaje. Una bifurcación de la sesión (de `/rewind`) también empieza sin límite. Un bucle, un ayudante o un agente en segundo plano que la sesión inicia tiene su propio coste: cada uno recibe como límite propio lo que en ese momento queda del límite de la sesión.

Un equipo (/team) tiene un solo límite para todos, sea cual sea la sesión en la que lo fijes: al 80 % te lo dice el responsable, y en el límite todos paran después de su paso.

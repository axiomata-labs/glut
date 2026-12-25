Lo que todas las sesiones de Glut han gastado este mes, y un aviso antes de que sea demasiado.

/spending — este mes: la suma, los modelos a los que fue, el mes anterior
/spending <month> — otro mes, como 2026-11
/spending warn <usd> — un aviso cuando el mes se acerca a esta suma, como 20
/spending warn off — sin aviso

Glut anota lo que cuesta cada respuesta de un modelo, venga de donde venga: un turno, un subagente, un resumen, `glut run`, un plan que corrió de noche. Todas las ventanas y terminales de este equipo cuentan juntas. Lo que paga un plan de suscripción, o un modelo sin precio conocido, aparece en tokens. Los modelos de este equipo o de tu red no se cuentan, salvo que les hayas puesto un precio en `settings.json`.

El aviso llega como mucho dos veces al mes: al 80 % de la suma y al alcanzarla. Solo lo dice y no detiene nada; para detener una sesión está `/budget`.

Glut calcula con los precios de la lista del proveedor. La factura es del proveedor: puede variar un poco — una respuesta que detienes no se cuenta, aunque muchos proveedores cobran lo ya escrito. Se cuenta desde la versión que trajo este comando y solo en este equipo, en `~/.glut/spending`; `glut spending` lo muestra en la shell.

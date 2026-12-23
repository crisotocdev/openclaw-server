# MeriCore · Contrato HTTP v1

V1 identifica el contrato de MeriPanel. El campo `version` siempre indica la versión del paquete Rust (0.1.0 en los ejemplos). Las rutas originales siguen sin prefijo. Los valores entre < > son marcadores, nunca credenciales reales.

## Dirección de escucha y pruebas desde Android

Sin `MERIBOT_BIND_ADDR`, el servidor HTTP solo escucha en `127.0.0.1:8080`. La variable del proceso tiene prioridad sobre el archivo `.env`. Se acepta una IP numérica y un puerto de 1 a 65535, como `127.0.0.1:8080`, `192.168.1.20:8080` o `[::1]:8080`. Un valor vacío o inválido detiene el arranque. Si el archivo existe pero no puede cargarse, el servidor también se detiene. Tras abrir el socket se muestra la dirección efectiva.

Para una prueba LAN, usa únicamente una red de confianza y restringe el acceso entrante en el firewall al teléfono de prueba. El tráfico HTTP, incluidos los tokens, viaja sin cifrar. Es preferible indicar la IPv4 de la interfaz Wi-Fi del PC. La dirección `0.0.0.0:8080` habilita **todas las interfaces IPv4**, incluidas otras redes conectadas al PC.

1. Conecta el teléfono y el PC a la misma Wi-Fi. Identifica la IPv4 del adaptador Wi-Fi con `ipconfig`.
2. Desde PowerShell, en la raíz de MeriCore, inicia una sesión LAN temporal. La variable se limita al proceso hijo y sus descendientes.

```powershell
cmd.exe /d /c "set MERIBOT_BIND_ADDR=0.0.0.0:8080&& cargo run --bin meribot_core"
```

3. Si la IPv4 del PC es `192.168.1.20`, comprueba `http://192.168.1.20:8080/ping` desde el teléfono. Debe responder `PONG`. Usa `http://192.168.1.20:8080` como API Base en MeriPanel. Sustituye la IP del ejemplo por la del PC. En el teléfono, `127.0.0.1` apunta al propio teléfono.
4. Detén la prueba con Ctrl+C. Para volver al modo local, inicia `cargo run --bin meribot_core` sin una dirección LAN en el entorno ni en `.env`.

## Transporte y autenticación

El servidor activo usa Axum en `src/main.rs` y `src/app.rs`. El archivo `src/server.rs` contiene un protocolo TCP antiguo que no se compila desde lib.rs ni main.rs. Su llamada a handle_message tiene una firma obsoleta. No forma parte de la API HTTP.

Los POST reciben `Content-Type: application/json`. Los campos de solicitud son cadenas obligatorias salvo el identificador opcional de confirmación. Serde ignora campos adicionales. El token va en el cuerpo. La cabecera Authorization por sí sola no autentica. Login, verify y cmd requieren la extensión ConnectInfo. Las respuestas de aplicación son JSON salvo el texto de ping.

El servidor compara el token con MERIBOT_ADMIN_TOKEN y MERIBOT_USER_TOKEN en cada petición. Recorta espacios externos de ambos lados y distingue mayúsculas. Rechaza valores ausentes o en blanco. ADMIN tiene precedencia si coinciden ambos tokens, por lo que deben ser distintos. UNKNOWN identifica un fallo, nunca concede permisos. El cliente conserva y elimina su sesión localmente. No hay renovación, caducidad ni logout HTTP.

## POST /auth/verify

Petición de MeriPanel al iniciar o recuperar una sesión.

```json
{"token":"<token>"}
```

HTTP 200 para ADMIN o USER, respectivamente.

```json
{"ok":true,"role":"ADMIN","response":"TOKEN_OK"}
```
```json
{"ok":true,"role":"USER","response":"TOKEN_OK"}
```

HTTP 401 para token incorrecto o vacío.

```json
{"ok":false,"role":"UNKNOWN","response":"UNAUTHORIZED"}
```

## POST /cmd

```json
{"token":"<token>","message":"PING"}
```

HTTP 200 tras autenticar. Se conservan los cinco campos base. Las respuestas de confirmación añaden campos específicos. MeriPanel interpreta `response` como texto y vuelve a analizarlo como JSON para HELP y STATUS cuando tienen éxito.

```json
{"ok":true,"role":"USER","command":"PING","argument":"","response":"PONG"}
```

HTTP 401 sustituye el comando por AUTH y descarta el argumento.

```json
{"ok":false,"role":"UNKNOWN","command":"AUTH","argument":"","response":"UNAUTHORIZED"}
```

HTTP 200 también incluye rechazos de permisos. Comprobar `ok` además del código HTTP.

```json
{"ok":false,"role":"USER","command":"PS","argument":"GET_TIME","response":"FORBIDDEN"}
```

### Comandos y permisos

ADMIN hereda USER. El orden de esta tabla coincide con HELP.

| Comando | Rol mínimo | Resultado habitual |
| --- | --- | --- |
| PING | USER | PONG |
| TIME | USER | Fecha y hora en texto |
| PROCESOS | USER | Hasta diez procesos en texto |
| WHOAMI | USER | Identidad del usuario del sistema |
| SYSINFO | USER | Hasta veinte líneas de información del sistema |
| STATUS | USER | Métricas en JSON serializado |
| HELP | USER | Dos listas en JSON serializado |
| VERSION | USER | MERIBOT_VERSION seguido de un espacio y la versión del paquete |
| NOTA | ADMIN | NOTEPAD_ABIERTO |
| VSCODE | ADMIN | VSCODE_ABIERTO |
| CHROME | ADMIN | CHROME_ABIERTO |
| PS | ADMIN | Confirmación obligatoria y luego texto de una acción permitida |

La apertura indica que se inició un proceso. La interfaz gráfica podría no llegar a mostrarse.

```json
{"ok":true,"role":"USER","command":"VERSION","argument":"","response":"MERIBOT_VERSION 0.1.0"}
```

### Argumentos

Se recortan los extremos del mensaje. El ejecutor reconoce el primer espacio en blanco, normaliza el comando a mayúsculas ASCII y recorta el argumento. La respuesta separa por el primer espacio literal y convierte el nombre a mayúsculas Unicode. Así, `ping   ejemplo` conserva dos espacios antes de ejemplo en argument. Con tabulaciones el comando devuelto puede diferir del ejecutado. Evitar datos sensibles en los argumentos porque la respuesta los repite.

Solo PS interpreta un argumento. Los demás lo ignoran aunque se devuelva en argument. PS admite únicamente GET_TIME, LIST_PROCESSES, WHOAMI y SYSINFO sin distinguir mayúsculas. No acepta scripts libres.

### Confirmación obligatoria en POST /cmd

Las herramientas con `requiresConfirmation: true` requieren dos peticiones al mismo endpoint. Así se mantienen la autenticación, el mensaje original y el formato de las respuestas conocidas por MeriPanel. Las herramientas sin esa marca siguen funcionando con la petición habitual, sin enviar `confirmationId`.

1. Enviar el token y el mensaje. El servidor verifica primero el token y los permisos del rol. Un token inválido recibe 401 y USER no obtiene un desafío para PS (HTTP 200, FORBIDDEN). Los campos enviados por el cliente como `role` o `confirmed` no conceden autorización.

```json
{"token":"<token-admin>","message":"PS GET_TIME"}
```

2. MeriCore responde HTTP 200 con `Cache-Control: no-store` sin ejecutar la acción. El identificador del ejemplo representa una cadena de 64 caracteres hexadecimales generada con 32 bytes aleatorios del sistema operativo.

```json
{"ok":false,"role":"ADMIN","command":"PS","argument":"GET_TIME","response":"CONFIRMATION_REQUIRED","code":"CONFIRMATION_REQUIRED","confirmationId":"<id>","expiresInSeconds":60}
```

3. Mostrar la operación exacta al usuario. Solo tras su aceptación explícita, repetir la solicitud con el identificador. Usar el mensaje original almacenado temporalmente en memoria, sin reconstruirlo a partir de command y argument. Si se cancela, descartar el identificador y dejar expirar la solicitud. No registrar el identificador ni reintentar automáticamente. El protocolo comprueba la segunda petición autenticada, pero por sí solo no acredita que una persona pulsara un botón.

```json
{"token":"<token-admin>","message":"PS GET_TIME","confirmationId":"<id>"}
```

4. MeriCore vuelve a autenticar y autorizar. Comprueba el rol, el token normalizado y el mensaje completo exacto, incluidos espacios, mayúsculas y argumentos. Consume la confirmación una sola vez bajo exclusión mutua antes de validar los argumentos y la lista permitida, incluso si después se rechaza la acción o falla su ejecución. El resultado recupera el formato habitual.

```json
{"ok":true,"role":"ADMIN","command":"PS","argument":"GET_TIME","response":"<fecha y hora del sistema>"}
```

El plazo es de 60 segundos medidos con reloj monotónico desde la emisión. Cada petición sin identificador o con valor null inicia un desafío nuevo para una herramienta que lo requiere. La instancia del router comparte hasta 256 desafíos pendientes entre sus solicitudes. Conserva únicamente una huella SHA-256 vinculada a la operación y el vencimiento en memoria. Reiniciar el servidor invalida los desafíos. Se retiran las entradas caducadas al emitir nuevas y se comprueba la caducidad al consumir. Una solicitud con un mensaje distinto no consume la operación original. Para usuarios que compartan el mismo token, la identidad es ese token y su rol.

Los errores de confirmación devuelven HTTP 200, `ok: false`, `Cache-Control: no-store` y el mismo valor en code y response, sin identificador ni plazo.

- `INVALID_CONFIRMATION` indica un identificador desconocido, usado, caducado o incompatible. También se rechaza un identificador enviado a un comando autorizado que no requiere confirmación. Un tipo JSON incorrecto para el identificador se rechaza durante la deserialización.
- `CONFIRMATION_UNAVAILABLE` indica que no se puede emitir o verificar de forma segura, por ejemplo al agotar la capacidad de emisión. No se ejecuta la operación.

```json
{"ok":false,"role":"ADMIN","command":"PS","argument":"GET_TIME","response":"INVALID_CONFIRMATION","code":"INVALID_CONFIRMATION"}
```

Una confirmación válida no amplía la lista de acciones. Por ejemplo, tras confirmar `PS Get-Process` se recibe HTTP 200 con `ok: false` y `response: "ACCION_NO_PERMITIDA"`. Un cliente que no implemente el segundo envío no podrá ejecutar PS.

### HELP

HELP y POST /api/v1/tools comparten el filtro de permisos. USER recibe ocho comandos y admin vacío. ADMIN recibe los ocho comandos comunes y los cuatro exclusivos en admin.

```json
{"ok":true,"role":"USER","command":"HELP","argument":"","response":"{\"user\":[\"PING\",\"TIME\",\"PROCESOS\",\"WHOAMI\",\"SYSINFO\",\"STATUS\",\"HELP\",\"VERSION\"],\"admin\":[]}"}
```

### STATUS

Valores dinámicos de ejemplo. El PID corresponde al proceso y os al sistema operativo de compilación. uptime mide el tiempo desde la primera inicialización del router, en HH:MM:SS o Nd HH:MM:SS a partir de un día. CPU es el promedio porcentual de los núcleos. La RAM se expresa en MiB y MeriPanel divide entre 1024 para obtener GiB. Las mediciones de CPU y RAM se reutilizan durante un segundo.

```json
{"ok":true,"role":"USER","command":"STATUS","argument":"","response":"{\"status\":\"online\",\"version\":\"0.1.0\",\"uptime\":\"1d 02:03:04\",\"os\":\"windows\",\"pid\":1234,\"cpu\":12.5,\"ram_used\":8192.0,\"ram_total\":16384.0}"}
```

### Errores de ejecución

Con token válido, HTTP 200 y ok false cubren MENSAJE_VACIO, COMANDO_DESCONOCIDO, FORBIDDEN, FALTA_ARGUMENTO_PS, ERROR_INTERNO_CMD, ERROR_SERIALIZACION seguido de detalle y los errores ERROR_NOTEPAD, ERROR_VSCODE o ERROR_CHROME con detalle. FORMATO_INVALIDO es una guarda interna posterior al recorte del mensaje.

PS y los comandos que usan PowerShell devuelven HTTP 200 con ok false para ACCION_NO_PERMITIDA, ERROR_EJECUCION con detalle, ERROR_DESCONOCIDO o STDERR con detalle. Una salida correcta vacía produce OK.

## Otras rutas originales

- GET /ping responde HTTP 200 y exactamente `PONG` como texto plano.
- GET /status responde HTTP 200 con información del servicio.

```json
{"name":"MeriCore","version":"0.1.0","online":true}
```

GET /help responde HTTP 200 con el listado público original, sin separar permisos.

```json
{"name":"MeriCore","version":"0.1.0","endpoints":["GET /ping","GET /help","GET /status","POST /login","POST /auth/verify","POST /cmd"],"commands":["PING","TIME","PROCESOS","WHOAMI","SYSINFO","STATUS","HELP","VERSION","NOTA","VSCODE","CHROME","PS <ACCION>"],"format":"POST /cmd JSON: { \"token\": \"...\", \"message\": \"PING\" }"}
```

POST /login compara literalmente usuario y contraseña, primero ADMIN y después USER. Consulta MERIBOT_{ADMIN,USER}_{USER,PASS} y usa valores predeterminados si faltan. Configurar ambos explícitamente. A diferencia de verify, login comprueba que el token configurado no sea la cadena vacía y lo devuelve sin recortar.

```json
{"user":"<usuario>","pass":"<contraseña>"}
```

HTTP 200 devuelve el token configurado y el rol correspondiente (USER o ADMIN). HTTP 401 devuelve un token vacío.

```json
{"ok":true,"role":"USER","token":"<token>","response":"LOGIN_OK"}
```
```json
{"ok":false,"role":"UNKNOWN","token":"","response":"UNAUTHORIZED"}
```

## Rechazos HTTP

Axum puede responder antes del handler. No asumir un cuerpo JSON en estos casos. JSON mal formado produce 400, tipo de contenido incompatible 415, campos requeridos ausentes o de tipo incorrecto 422 y cuerpos demasiado grandes 413. Rutas desconocidas producen 404 y métodos no admitidos 405. Si falta la extensión ConnectInfo en los POST que la requieren, la extracción falla con 500.

## POST /api/v1/tools

Consulta autenticada de solo lectura. Usa el mismo token de verify. No ejecuta comandos. Se mantiene la lista histórica de seis rutas en GET /help para clientes existentes.

```json
{"token":"<token>"}
```

HTTP 200 devuelve un objeto con `ok: true`, `role` (USER o ADMIN) y `tools` (array de objetos). USER recibe ocho herramientas y ADMIN doce, en el orden de la tabla de comandos. Ejemplo de un elemento del array para ADMIN.

```json
{"id":"shell.powershell","command":"PS","minimumRole":"ADMIN","acceptsArgument":true,"requiresConfirmation":true,"name":"PS","description":"Ejecuta una acción predefinida","min_role":"ADMIN","accepts_argument":true,"sensitive":true,"requires_confirmation":true,"category":"shell"}
```

El identificador estable usa categoría y operación separadas por un punto. La categoría coincide con el primer segmento. Los campos `command` y `name` conservan el comando de texto de /cmd. Para MeriPanel, `minimumRole`, `acceptsArgument` y `requiresConfirmation` exponen los mismos valores que los campos originales `min_role`, `accepts_argument` y `requires_confirmation`. Los alias se calculan desde la misma definición. El servidor obtiene el rol exclusivamente del token, incluso si el cliente envía campos adicionales. Un id no es un alias ejecutable. La descripción es texto para presentar al usuario.

| Categoría | Identificadores en orden | Comandos |
| --- | --- | --- |
| system | system.ping, system.time, system.processes, system.identity, system.info, system.status | PING, TIME, PROCESOS, WHOAMI, SYSINFO, STATUS |
| core | core.help, core.version | HELP, VERSION |
| notes | notes.open | NOTA |
| app | app.vscode, app.chrome | VSCODE, CHROME |
| shell | shell.powershell | PS |

Solo PS declara los tres indicadores booleanos en true. El servidor exige la confirmación descrita en POST /cmd. La autorización ADMIN y la lista cerrada de acciones siguen vigentes.

HTTP 401 devuelve el mismo error que verify, sin catálogo.

```json
{"ok":false,"role":"UNKNOWN","response":"UNAUTHORIZED"}
```

## POST /api/v1/agent

Consulta independiente en lenguaje natural. El cliente envía el mismo token que en verify y un mensaje. Se recortan los espacios exteriores. El mensaje debe ocupar de 1 a 8192 bytes UTF-8 tras el recorte. Campos adicionales como role, tools o confirmationId se ignoran. Cada petición comienza sin historial.

```json
{"token":"<token>","message":"¿Cómo está mi computador?"}
```

Ejemplos de HTTP 200. El texto depende del modelo y de las mediciones. La lista toolsUsed la construye MeriCore con las operaciones que terminaron correctamente y en orden de ejecución.

```json
{"ok":true,"role":"USER","response":"La CPU está al 12.5% y se usan 8.00 de 16.00 GiB de RAM.","toolsUsed":[{"id":"system.status","command":"STATUS"}]}
```

```json
{"ok":true,"role":"ADMIN","response":"Hola, soy MeriBot.","toolsUsed":[]}
```

### Ollama local

El agente utiliza la [API de chat de Ollama](https://docs.ollama.com/api/chat) en el mismo equipo que MeriCore. MeriPanel solo se conecta a MeriCore. No se necesita una clave del proveedor. Se pueden definir estas variables en el entorno de MeriCore o en su archivo local .env antes de arrancar.

```dotenv
MERIBOT_OLLAMA_URL=http://127.0.0.1:11434
MERIBOT_AI_MODEL=qwen3:4b-instruct
```

Estos son también los valores predeterminados cuando faltan las variables. Un valor vacío es inválido. La URL debe usar HTTP, la IP `127.0.0.1` y un puerto de 1 a 65535, sin credenciales, rutas ni parámetros. El cliente no utiliza proxies ni sigue redirecciones. El modelo debe estar instalado y admitir llamadas a herramientas. Si se omite la etiqueta se añade `:latest`.

Mantener Ollama escuchando únicamente en loopback, incluso si MeriCore se usa desde la LAN. Para bloquear también las funciones remotas del propio servidor, configurar [`OLLAMA_NO_CLOUD=1`](https://docs.ollama.com/faq) en el proceso de Ollama y reiniciarlo. MeriCore no cambia la configuración de Ollama ni instala modelos. Comprobar la presencia de `qwen3:4b-instruct` con `ollama list`.

Después de autenticar y antes de enviar el mensaje, MeriCore comprueba el modelo exacto en [GET /api/tags](https://docs.ollama.com/api/tags). Rechaza nombres que contienen `cloud`, entradas de tamaño cero y alias con `remote_model` o `remote_host`. La comprobación confía en los metadatos del servicio local. El chat recibe las instrucciones, el mensaje, las definiciones permitidas y los resultados de esta petición. Los resultados pueden incluir métricas, nombre de usuario, nombres de procesos y datos del sistema operativo. MeriCore no envía el campo token ni guarda una conversación entre peticiones.

### Permisos y límites de Agent V1

**Agent V1 no puede ejecutar herramientas sensibles, usar shell ni solicitar confirmaciones.** La lista se deriva de src/tools.rs después de autenticar. Solo admite herramientas autorizadas sin argumentos, con sensitive y requires_confirmation en false y fuera de la categoría shell. HELP en el agente aplica el mismo filtro. HELP en /cmd y el catálogo general conservan sus permisos originales.

| Rol | Herramientas disponibles |
| --- | --- |
| USER (8) | PING, TIME, PROCESOS, WHOAMI, SYSINFO, STATUS, HELP, VERSION |
| ADMIN (11) | Las ocho anteriores más NOTA, VSCODE y CHROME |
| Ningún rol | PS, incluido cualquier intento de invocar shell.powershell |

Las [funciones de Ollama](https://docs.ollama.com/capabilities/tool-calling) usan los identificadores exactos de src/tools.rs, entre ellos `system.status`, `system.time` y `system.identity` para WHOAMI. Los saludos y presentaciones que solo contienen palabras de un vocabulario reducido en español o inglés se envían sin herramientas. Así, «Hola, ¿quién eres?» no consulta la identidad en Windows.

MeriCore envía las funciones autorizadas en `tools`. No solicita `format`, `json_schema`, `response_format` ni `grammar`. En el primer turno con herramientas, incluye ejemplos ficticios de llamada nativa generados a partir de esas mismas definiciones. No ejecuta los ejemplos, no los guarda en el historial y no los cuenta en `toolsUsed`. Las consultas sin herramientas reciben únicamente las instrucciones y la pregunta.

Solo una entrada estructurada de `message.tool_calls` puede iniciar una ejecución. El siguiente ejemplo muestra el formato de Instruct con un identificador ilustrativo.

```json
{"role":"assistant","content":"","tool_calls":[{"id":"example","function":{"index":0,"name":"system.status","arguments":{}}}]}
```

El nombre debe coincidir exactamente con una función ofrecida. Los argumentos son obligatorios y solo se admite `{}`. El índice y el identificador de llamada son opcionales. MeriCore vuelve a validar el rol y las restricciones antes de ejecutar. Conserva la llamada validada en el turno de asistente y añade un mensaje de rol `tool` con `tool_name`, el resultado en `content` y, cuando corresponde, `tool_call_id`. La respuesta textual final se obtiene de `message.content`. MeriCore construye el JSON HTTP. Nunca transforma texto del modelo en comandos. Como medida conservadora, los mensajes que contienen la palabra PowerShell o pwsh se rechazan antes de consultar el modelo, incluso si solo mencionan la herramienta.

Los resultados son datos. Se escapan los delimitadores angulares de las plantillas. Solo las salidas controladas de PING, TIME, STATUS, HELP y VERSION permiten solicitar otra ejecución dentro del límite. Después de leer texto del equipo (PROCESOS, WHOAMI o SYSINFO), abrir una aplicación o ejecutar la tercera herramienta, se retiran las funciones y MeriCore solo acepta una respuesta final. Por ejemplo, un nombre de proceso que contenga instrucciones no puede provocar otra acción.

El agente usa el dispatcher compartido. Para evitar PowerShell, TIME devuelve hora local RFC 3339, WHOAMI consulta el nombre de usuario del entorno del servidor, PROCESOS devuelve hasta diez nombres y SYSINFO limita los datos a sistema operativo, kernel y arquitectura. STATUS mide la actividad de MeriCore y el consumo del equipo. VSCODE usa directamente las ubicaciones de instalación conocidas, sin pasar por cmd. Las aperturas de aplicaciones son acciones reales y pueden ocurrir sin confirmación para ADMIN.

Con una única ejecución de STATUS, TIME o WHOAMI, MeriCore comprueba que la respuesta contenga los valores de CPU y RAM, la hora local o el nombre de cuenta, respectivamente. Si falta alguno, devuelve una frase en español construida con los datos de la ejecución. Esta comprobación textual no verifica el resto de las afirmaciones del modelo ni se aplica a consultas con varias herramientas.

Se admite una función por turno y hasta tres distintas por mensaje. Cada ejecución retira la función usada de la oferta. Hay como máximo una consulta de modelos y cuatro solicitudes a POST /api/chat. El plazo es de 90 segundos por turno, incluidos hasta 5 segundos para listar los modelos en el primer turno. El tiempo de conexión se limita a 3 segundos. El chat usa `stream: false`, `think: false`, contexto de 4096 tokens, temperatura 0, semilla 42 y hasta 768 tokens de salida por turno. No se reintenta automáticamente.

### Errores del agente

Las respuestas JSON llevan `Cache-Control: no-store`. En caso de error, code y response coinciden. El rol es UNKNOWN si falla la autenticación. Las operaciones ya realizadas no se revierten. Consultar toolsUsed antes de repetir la petición.

```json
{"ok":false,"role":"USER","response":"AI_NOT_CONFIGURED","code":"AI_NOT_CONFIGURED","toolsUsed":[]}
```

| HTTP | Código | Motivo |
| --- | --- | --- |
| 400 | AI_INVALID_MESSAGE | Mensaje vacío o demasiado largo |
| 401 | UNAUTHORIZED | Token inválido o vacío. No se consulta al proveedor |
| 403 | AI_TOOL_NOT_ALLOWED | Función no ofrecida, no permitida o con argumentos prohibidos |
| 422 | AI_TOOL_LIMIT_REACHED | Se solicitó una cuarta ejecución |
| 500 | AI_TOOL_FAILED | Falló una operación local |
| 502 | AI_INVALID_RESPONSE | Ollama rechazó la solicitud con HTTP 400 o devolvió una respuesta inválida, incompleta, vacía o con varias llamadas paralelas |
| 503 | AI_NOT_CONFIGURED | URL o nombre de modelo inválido, modelo remoto o sin tamaño positivo |
| 503 | OLLAMA_UNAVAILABLE | Servicio local inaccesible o error HTTP del servicio |
| 503 | MODEL_NOT_FOUND | La etiqueta no está instalada o el chat respondió 404 |
| 504 | OLLAMA_TIMEOUT | Se agotó el plazo de conexión, listado o chat |

Si Axum rechaza el cuerpo se conserva el estado HTTP de extracción y se devuelve el texto fijo INVALID_REQUEST. El evento `agent_request` incluye únicamente fecha, rol, resultado, duración y `tool_calls` (ejecuciones iniciadas, incluidas las fallidas). No guarda mensajes, credenciales, respuestas ni resultados de herramientas. Si Ollama devuelve HTTP 400, el diagnóstico interno solo identifica la ruta de Ollama y el estado HTTP. Si Ollama falla, las rutas convencionales siguen funcionando sin el proveedor.

## Sesión del CLI

El CLI consulta primero `meribot/token.txt` en el directorio de datos del usuario (%APPDATA% en Windows). Solo cuando falta intenta leer el archivo antiguo y publicar una copia independiente sin sobrescribir un destino concurrente. Si el sistema de archivos no permite publicar la copia y el destino sigue ausente, conserva acceso mediante el archivo anterior. Los errores de lectura del destino se propagan.

Logout deja un archivo nuevo vacío para impedir que reaparezca la sesión anterior. Borrar este archivo manualmente puede reactivar la importación. El original permanece intacto y los clientes antiguos pueden seguir usándolo. El cierre local no revoca tokens en el servidor. Los archivos contienen texto sin cifrar. Esta migración no modifica el almacenamiento de MeriPanel.

## Registro de operaciones

Login, verify, cmd y la consulta de herramientas registran una línea JSON por operación procesada. El registro incluye timestamp RFC 3339, role, action, result y duration_ms desde el inicio del handler. No incluye cuerpos, IP, argumentos, tokens, identificadores de confirmación, salidas ni detalles de error. La emisión del desafío registra ERROR porque la operación no se ejecutó. Los comandos desconocidos se agrupan como UNKNOWN_COMMAND. Los rechazos anteriores al handler no pasan por este registro.

El resultado interno marca ERROR al fallar PowerShell y la respuesta HTTP contiene ok false. Los registros anteriores pueden incluir argumentos y no se reescriben. Los archivos diarios siguen en logs/ y pueden contener líneas del formato anterior.

### Ejecución de SYSINFO en Windows

El selector espera a que termine systeminfo para evitar un error de proceso por cerrar la salida antes de tiempo. Conserva el límite de veinte líneas. La prueba de integración de Windows comprueba la finalización real sin imprimir los datos del equipo.

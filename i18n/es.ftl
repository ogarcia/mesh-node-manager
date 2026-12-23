## Aplicación

app-tagline = Gestiona los nodos de tu dispositivo
about = Consulta y limpia los nodos que guarda un dispositivo Meshtastic o MeshCore.

## Ayuda de la línea de órdenes

help-usage = Uso:
heading-commands = Órdenes
heading-connection = Conexión
heading-selection = Selección
heading-output = Salida
heading-action = Acción
heading-arguments = Argumentos
cmd-list = Mostrar los nodos del dispositivo (orden por defecto)
cmd-clean = Eliminar nodos por tipo, antiguos o parcialmente conocidos
cmd-remove = Eliminar nodos concretos
cmd-add = Añadir nodos a partir de los enlaces que los comparten
cmd-favorite = Marcar nodos como favoritos
cmd-unfavorite = Quitar nodos de favoritos
cmd-ignore = Ignorar nodos (solo Meshtastic)
cmd-unignore = Dejar de ignorar nodos (solo Meshtastic)
cmd-set-time = Poner el reloj del dispositivo en la hora del sistema
help-serial = Conectar por serie. DEVICE (p. ej. /dev/ttyUSB0) se detecta automáticamente si se omite. Nunca recurre a TCP
help-tcp = Conectar por TCP. HOST puede ser host, host:puerto o http://host:puerto; por defecto, localhost. Sin puerto se prueban el 4403 (Meshtastic) y el 5000 (MeshCore). Nunca recurre a serie
help-mesh = Red del dispositivo. Se detecta automáticamente si se omite
help-type = Seleccionar nodos de estos tipos, separados por comas: los de MeshCore (companion, repeater, room, sensor) o los roles de Meshtastic (client, router, tracker…)
help-unknown = Seleccionar nodos parcialmente conocidos (sin NodeInfo completo), solo en Meshtastic. Allí es lo predeterminado si no se indica otra selección
help-older-than = Seleccionar nodos que no se oyen desde hace más de DURATION (p. ej. 30m, 24h, 7d, 2w). Si se indican varias selecciones, deben cumplirse todas
help-include-never = Con --older-than, seleccionar también los nodos sin hora de última escucha
help-nodes = Nodos. En Meshtastic, su identificador: !aabbccdd, 0xaabbccdd o un número decimal. En MeshCore, el principio de su clave pública: aabbccddeeff
help-links = Enlaces que comparten un nodo, entre comillas: https://meshtastic.org/v/#… en Meshtastic, o meshcore://… en MeshCore
help-sort-by = Columna por la que ordenar la tabla
help-reverse = Invertir el orden (fecha: los más antiguos primero; texto: Z→A)
help-verbose = Aumentar el detalle (-v datos de conexión, -vv depuración)
help-dry-run = Mostrar qué se eliminaría sin cambiar nada
help-yes = Eliminar sin pedir confirmación
help-help = Mostrar la ayuda
help-version = Mostrar la versión
help-examples =
    Ejemplos:
      mesh-node-manager                              Muestra los nodos, detectando el dispositivo
      mesh-node-manager -t 192.168.1.10              Muestra los nodos de un dispositivo accesible por TCP
      mesh-node-manager list -T repeater,room        Muestra solo los repetidores y las salas
      mesh-node-manager clean -n                     Muestra qué nodos parcialmente conocidos se eliminarían
      mesh-node-manager clean -o 30d                 Elimina los nodos que no se oyen desde hace 30 días
      mesh-node-manager clean -T companion -o 7d     Elimina los compañeros que no se oyen desde hace 7 días
      mesh-node-manager remove '!aabbccdd'           Elimina un nodo concreto
      mesh-node-manager add 'meshcore://…'           Añade un nodo a partir del enlace que lo comparte
      mesh-node-manager unfavorite '!aabbccdd'       Quita un favorito para poder eliminarlo

    Los favoritos y los nodos ignorados nunca se eliminan.
    Usa «mesh-node-manager <COMMAND> --help» para ver las opciones de cada orden.

## Errores de argumentos

error-duration = duración no válida '{ $value }'; usa p. ej. 30m, 24h, 7d o 2w
error-host = host no válido '{ $value }'; usa p. ej. 192.168.1.10 o 192.168.1.10:4403
error-mesh = red no válida '{ $value }'; usa meshtastic o meshcore
error-env-both = { $serial } y { $tcp } no pueden usarse a la vez; quita una o indica --serial o --tcp
error-node-id = nodo no válido '{ $value }'; usa p. ej. !aabbccdd (Meshtastic) o aabbccddeeff (MeshCore)
error-link = no es un enlace que comparta un nodo: https://meshtastic.org/v/#… o meshcore://contact/add?…. Ponlo entre comillas, porque & y # significan otra cosa para el intérprete de órdenes
error-link-channel = es un enlace de canales, no de un nodo
error-not-in-mesh = «{ $what }» no existe en { $mesh }
error-no-criterion = indica qué nodos limpiar, con --type o --older-than

## Conexión

connecting-serial = Conectando por serie a { $device }…
connecting-tcp = Conectando por TCP a { $address }…
serial-multiple = Hay varios puertos serie ({ $ports }); se usa { $port }. Usa --serial DEVICE para elegir otro.
serial-none-fallback = No se ha detectado ningún dispositivo serie. Probando TCP en localhost…
error = Error:
error-connect = no se pudo conectar con el dispositivo
error-no-serial = no se ha encontrado ningún dispositivo serie; conecta uno o usa --tcp
error-tcp-timeout = se agotó el tiempo esperando la conexión
error-not-recognised = no responde como un dispositivo Meshtastic ni como uno MeshCore. En MeshCore, solo sirve el firmware companion, y su versión para esta conexión (USB o wifi)
error-no-answer = el dispositivo no respondió
error-nodes-timeout = se agotó el tiempo esperando los nodos del dispositivo
error-connection-closed = el dispositivo cerró la conexión
error-no-own-node = el dispositivo no informó de su propio número de nodo
error-rejected = el dispositivo rechazó la petición ({ $reason })
error-link-mesh = el enlace de { $id } es de un nodo { $mesh }, pero el dispositivo es { $device }; no se ha añadido nada
error-key-verified = su clave está marcada como verificada en el dispositivo, y la del enlace es otra
error-set-time = No se pudo poner la hora del dispositivo:
error-clock-ahead = su reloj va { $delta } adelantado, y el firmware no deja atrasarlo
time-set = Reloj del dispositivo puesto en la hora del sistema.
time-set-unconfirmed = Hora enviada, pero el dispositivo no lo confirmó.

## Tabla de nodos

summary-one = El dispositivo { $mesh } guarda { $count } nodo.
summary-other = El dispositivo { $mesh } guarda { $count } nodos.
summary-capacity-one = El dispositivo { $mesh } guarda { $count } nodo, de { $capacity } posibles.
summary-capacity-other = El dispositivo { $mesh } guarda { $count } nodos, de { $capacity } posibles.
no-nodes = El dispositivo no guarda otros nodos.
no-nodes-of-type = No hay ningún nodo de ese tipo.
of-type-one = { $count } nodo del tipo pedido
of-type-other = { $count } nodos del tipo pedido
to-delete-zero = Ningún nodo que eliminar
to-delete-one = { $count } nodo que eliminar
to-delete-other = { $count } nodos que eliminar
criteria-unknown = parcialmente conocidos
criteria-type = de tipo { $types }
criteria-older = sin oírse desde hace más de { $age }
criteria-older-or-never = sin oírse desde hace más de { $age } o nunca oídos
criteria-explicit = nodos solicitados
col-id = ID de nodo
col-key = Clave
col-name = Nombre
col-long-name = Nombre largo
col-short-name = Corto
col-type = Tipo
col-route = Ruta
col-hardware = Hardware
col-last-heard = Última escucha
col-ago = Hace
route-direct = directa
route-hops-one = { $count } salto
route-hops-other = { $count } saltos
never-heard = nunca
legend-own = nodo propio
legend-delete = a eliminar
legend-favorite = favorito
legend-ignored = ignorado
legend-unknown = parcialmente conocido

## Avisos

skip-not-found = { $id } no está entre los nodos del dispositivo.
skip-ambiguous =
    { $id } puede ser cualquiera de estos nodos; indica más dígitos:
    { $ids }
skip-own = { $id } es el nodo propio del dispositivo; se omite.
skip-favorite = { $id } es favorito y no se eliminará; quítalo antes de favoritos con la orden unfavorite.
skip-ignored = { $id } está ignorado y no se eliminará, porque se perdería la marca; usa antes la orden unignore.
note-clock-behind = El reloj del dispositivo va { $delta } atrasado, y la última escucha de los nodos puede parecer más antigua de lo que es. La orden set-time lo pone en hora.
note-clock-ahead = El reloj del dispositivo va { $delta } adelantado, y la última escucha de los nodos puede parecer más reciente de lo que es.
note-protected-one = Se conserva { $count } nodo que cumple la selección por ser favorito o estar ignorado.
note-protected-other = Se conservan { $count } nodos que cumplen la selección por ser favoritos o estar ignorados.
note-never-heard-one = Se conserva { $count } nodo sin hora de última escucha. Probablemente el dispositivo no tenía la hora cuando lo oyó. Usa --include-never para seleccionarlo también y la orden set-time para darle la hora actual al dispositivo.
note-never-heard-other = Se conservan { $count } nodos sin hora de última escucha. Probablemente el dispositivo no tenía la hora cuando los oyó. Usa --include-never para seleccionarlos también y la orden set-time para darle la hora actual al dispositivo.

## Eliminación

all-clean = ¡Todo limpio!
nothing-to-delete = No hay nada que eliminar.
dry-run = Simulación:
dry-run-summary-one = se eliminaría { $count } nodo. No se ha cambiado nada.
dry-run-summary-other = se eliminarían { $count } nodos. No se ha cambiado nada.
confirm-one = ¿Eliminar { $count } nodo?
confirm-other = ¿Eliminar { $count } nodos?
confirm-hint = [s/N]
# Respuestas aceptadas como «sí», separadas por comas (en minúsculas).
confirm-yes-answers = s, si, sí, y, yes
cancelled = Cancelado. No se ha eliminado ningún nodo.
removed = Eliminado { $id } ({ $name })
removed-unconfirmed = Enviada la eliminación de { $id } ({ $name }), pero sin confirmar
remove-failed = No se pudo eliminar { $id }: { $error }
result-one = { $removed } de { $count } nodo eliminado.
result-other = { $removed } de { $count } nodos eliminados.

## Alta de nodos

added = Añadido { $id } ({ $name })
add-updated = Actualizado { $id } ({ $name }), que el dispositivo ya conocía, con los datos del enlace
add-already = { $id } ({ $name }) ya está entre los nodos del dispositivo.
add-unconfirmed = Enviado { $id } ({ $name }), pero sin confirmar
add-failed = No se pudo añadir { $id } ({ $name }): { $error }
note-added-ignored = El enlace pide ignorar { $id }; la orden unignore lo deshace.
note-added-favorite = Meshtastic marca como favoritos los nodos añadidos así, para no descartarlos cuando se queda sin sitio. La orden unfavorite les quita la marca.

## Marcas de nodo

flag-unconfirmed = Cambio de { $id } ({ $name }) enviado, pero sin confirmar
flag-failed = No se pudo cambiar { $id }: { $error }
favorite-already = { $id } ya es favorito.
favorite-not = { $id } no es favorito.
favorite-added = Añadido { $id } ({ $name }) a favoritos
favorite-removed = Quitado { $id } ({ $name }) de favoritos
ignore-already = { $id } ya está ignorado.
ignore-not = { $id } no está ignorado.
ignore-added = Ahora se ignora { $id } ({ $name })
ignore-removed = Ya no se ignora { $id } ({ $name })

<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE TS>
<TS version="2.1" language="en_US" sourcelanguage="es_ES">
  <context>
    <name>Luna</name>
    <message>
      <source>Tiempo restante</source>
      <translation>Time remaining</translation>
    </message>
    <message>
      <source>Velocidad</source>
      <translation>Speed</translation>
    </message>
    <message>
      <source>Finalizando…</source>
      <translation>Finishing…</translation>
    </message>
    <message>
      <source>Transferencias</source>
      <translation>Transfers</translation>
    </message>
    <message>
      <source>No hay transferencias activas.</source>
      <translation>No active transfers.</translation>
    </message>
    <message>
      <source>Descargando</source>
      <translation>Downloading</translation>
    </message>
    <message>
      <source>Subiendo</source>
      <translation>Uploading</translation>
    </message>
    <message>
      <source>Cancelando…</source>
      <translation>Cancelling…</translation>
    </message>
    <message>
      <source>Calculando…</source>
      <translation>Calculating…</translation>
    </message>
    <message>
      <source>Velocidad: %1</source>
      <translation>Speed: %1</translation>
    </message>
    <message>
      <source>Origen</source>
      <translation>Source</translation>
    </message>
    <message>
      <source>Destino</source>
      <translation>Destination</translation>
    </message>
    <message>
      <source>Máximo: %1</source>
      <translation>Peak: %1</translation>
    </message>
    <message>
      <source>Ahora</source>
      <translation>Now</translation>
    </message>
    <message>
      <source>En honor a mi gata siamesa Luna.</source>
      <translation>In honor of my Siamese cat Luna.</translation>
    </message>
    <message>
      <source>Explorador de archivos ligero hecho en Rust.</source>
      <translation>Lightweight file manager written in Rust.</translation>
    </message>
    <message>
      <source>Pausar</source>
      <translation>Pause</translation>
    </message>
    <message>
      <source>Versión %1</source>
      <translation>Version %1</translation>
    </message>
    <message>
      <location filename="../src/actions.cpp" line="19" />
      <source>#!/bin/sh
# Nombre: Convertir a MP3
# Tipos: audio/*; video/*
# Terminal: sí
#
# Las acciones de Luna son programas de esta carpeta. Reciben los archivos
# seleccionados como argumentos y se ejecutan en la carpeta que los contiene.
# Haz este archivo ejecutable (chmod +x) para que salga en el menú.
for f in "$@"; do
  ffmpeg -n -i "$f" -q:a 2 "${f%.*}.mp3"
done
</source>
      <translation>#!/bin/sh
# Name: Convert to MP3
# Types: audio/*; video/*
# Terminal: yes
#
# Luna's actions are the programs in this folder. They get the selected
# files as arguments and run in the folder that holds them.
# Make this file executable (chmod +x) for it to show in the menu.
for f in "$@"; do
  ffmpeg -n -i "$f" -q:a 2 "${f%.*}.mp3"
done
</translation>
    </message>
    <message>
      <location filename="../src/actions.cpp" line="90" />
      <source>No se pudo abrir el terminal para «%1»</source>
      <translation>Could not open the terminal for “%1”</translation>
    </message>
    <message>
      <location filename="../src/actions.cpp" line="100" />
      <source>«%1» falló: %2</source>
      <translation>“%1” failed: %2</translation>
    </message>
    <message>
      <location filename="../src/actions.cpp" line="100" />
      <source>código %1</source>
      <translation>code %1</translation>
    </message>
    <message>
      <location filename="../src/actions.cpp" line="105" />
      <source>No se pudo ejecutar «%1»</source>
      <translation>Could not run “%1”</translation>
    </message>
    <message>
      <location filename="../src/admin.cpp" line="38" />
      <source>Sin la contraseña de administrador no se puede entrar.</source>
      <translation>Without the administrator password it cannot be opened.</translation>
    </message>
    <message>
      <location filename="../src/admin.cpp" line="40" />
      <source>Cancelado.</source>
      <translation>Canceled.</translation>
    </message>
    <message>
      <location filename="../src/admin.cpp" line="347" />
      <source>Ese nombre no vale.</source>
      <translation>That name is not valid.</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="293" />
      <source>Abrir con…</source>
      <translation>Open With…</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="297" />
      <source>Elige la aplicación para abrir «%1»</source>
      <translation>Choose the application to open “%1”</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="298" />
      <source>Elige la aplicación para abrir %1 archivos</source>
      <translation>Choose the application to open %1 files</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="302" />
      <source>Buscar aplicación…</source>
      <translation>Search applications…</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="307" />
      <source>Usar siempre para «%1»</source>
      <translation>Always use for “%1”</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="310" />
      <source>Abrir</source>
      <translation>Open</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="311" />
      <source>Cancelar</source>
      <translation>Cancel</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="347" />
      <source>  (predeterminada)</source>
      <translation>  (default)</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="354" />
      <source>Recomendadas</source>
      <translation>Recommended</translation>
    </message>
    <message>
      <location filename="../src/apps.cpp" line="357" />
      <source>Todas las aplicaciones</source>
      <translation>All Applications</translation>
    </message>
    <message>
      <location filename="../src/archives.cpp" line="94" />
      <source>Está cifrado: hace falta la contraseña.</source>
      <translation>It's encrypted: the password is needed.</translation>
    </message>
    <message>
      <location filename="../src/archives.cpp" line="100" />
      <source>No está en el comprimido.</source>
      <translation>It's not in the archive.</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="180" />
      <source>No se pudo preparar el archivo del portal.</source>
      <translation>Could not prepare the portal file.</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="186" />
      <source>No se instaló el archivo del portal (hace falta la contraseña de administrador).</source>
      <translation>The portal file was not installed (the administrator password is needed).</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="191" />
      <source>No se pudo escribir %1.</source>
      <translation>Could not write %1.</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="271" />
      <source>Guardar</source>
      <translation>Save</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="280" />
      <source>Atrás (Alt+←)</source>
      <translation>Back (Alt+←)</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="281" />
      <source>Adelante (Alt+→)</source>
      <translation>Forward (Alt+→)</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="282" />
      <source>Carpeta superior (Alt+↑)</source>
      <translation>Parent Folder (Alt+↑)</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="302" />
      <source>Nombre:</source>
      <translation>Name:</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="322" />
      <source>Elegir</source>
      <translation>Select</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="441" />
      <source>Reemplazar</source>
      <translation>Replace</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="441" />
      <source>Ya existe «%1». ¿Reemplazarlo?</source>
      <translation>“%1” already exists. Replace it?</translation>
    </message>
    <message>
      <location filename="../src/chooser.cpp" line="453" />
      <source>Ya existen en esa carpeta: %1. ¿Reemplazarlos?</source>
      <translation>Already in that folder: %1. Replace them?</translation>
    </message>
    <message>
      <location filename="../src/clip.cpp" line="90" />
      <source>No tiene audio</source>
      <translation>It has no audio</translation>
    </message>
    <message>
      <location filename="../src/clip.cpp" line="107" />
      <source>Formato de audio desconocido</source>
      <translation>Unknown audio format</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="96" />
      <source>Comparar «%1» con «%2»</source>
      <translation>Compare “%1” with “%2”</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="100" />
      <source>Incluir archivos ocultos</source>
      <translation>Include hidden files</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="101" />
      <source>Mostrar también los iguales</source>
      <translation>Also show the identical ones</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="102" />
      <source>Comparar de nuevo</source>
      <translation>Compare again</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="112" />
      <source>Archivo</source>
      <translation>File</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="112" />
      <source>Diferencia</source>
      <translation>Difference</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="119" />
      <source>Copiar a «%1» →</source>
      <translation>Copy to “%1” →</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="120" />
      <source>← Copiar a «%1»</source>
      <translation>← Copy to “%1”</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="121" />
      <source>Sincronizar los dos</source>
      <translation>Sync both</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="123" />
      <source>Cerrar</source>
      <translation>Close</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="130" />
      <source>Se copia lo marcado que falta en un lado o es más nuevo en el otro; lo más viejo se reemplaza. Nada se borra.</source>
      <translation>What is ticked and missing on one side or newer on the other is copied; the older one is replaced. Nothing is deleted.</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="157" />
      <source>Comparando…</source>
      <translation>Comparing…</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="190" />
      <source>Solo en «%1»</source>
      <translation>Only in “%1”</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="192" />
      <source>Más nuevo en «%1»</source>
      <translation>Newer in “%1”</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="194" />
      <source>Distintos, misma fecha</source>
      <translation>Different, same date</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="195" />
      <source>Iguales</source>
      <translation>Identical</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="208" />
      <source>Tienen la misma fecha y distinto tamaño: decide tú cuál vale.</source>
      <translation>They have the same date and a different size: you decide which one is right.</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="213" />
      <source>Las dos carpetas están vacías.</source>
      <translation>Both folders are empty.</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="213" />
      <source>Las dos carpetas tienen lo mismo (%1 archivos).</source>
      <translation>Both folders hold the same (%1 files).</translation>
    </message>
    <message>
      <location filename="../src/compare.cpp" line="215" />
      <source>Faltan en «%1»: %2 · faltan en «%3»: %4 · más nuevos en «%5»: %6 · en «%7»: %8 · distintos: %9</source>
      <translation>Missing in “%1”: %2 · missing in “%3”: %4 · newer in “%5”: %6 · in “%7”: %8 · different: %9</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="85" />
      <source>La contraseña no es correcta.</source>
      <translation>The password is wrong.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="86" />
      <source>No tienes la clave privada con la que se cifró.</source>
      <translation>You don't have the private key it was encrypted for.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="88" />
      <source>No es un archivo cifrado con GPG.</source>
      <translation>It's not a GPG-encrypted file.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="96" />
      <source>Firma válida de %1</source>
      <translation>Valid signature from %1</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="97" />
      <source>⚠ ¡La firma NO es válida: el archivo se ha modificado!</source>
      <translation>⚠ The signature is NOT valid: the file has been tampered with!</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="98" />
      <source>Firmado con una clave que no tienes</source>
      <translation>Signed with a key you don't have</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="218" />
      <source>Cifrado en «%1»</source>
      <translation>Encrypted into “%1”</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="218" />
      <source>No se pudo cifrar: %1</source>
      <translation>Couldn't encrypt: %1</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="276" />
      <source>No se pudo descifrar: %1</source>
      <translation>Couldn't decrypt: %1</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="291" />
      <source>Descifrado en «%1»</source>
      <translation>Decrypted into “%1”</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="309" />
      <source>Creado el par de claves de %1</source>
      <translation>Created the key pair for %1</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="309" />
      <source>No se pudo crear la clave: %1</source>
      <translation>Couldn't create the key: %1</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="325" />
      <source>Claves importadas: %1</source>
      <translation>Keys imported: %1</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="325" />
      <source>No se pudo importar: %1</source>
      <translation>Couldn't import: %1</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="336" />
      <source>Crear mi par de claves</source>
      <translation>Create my key pair</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="338" />
      <source>Con tu par de claves otros pueden cifrarte archivos que solo tú abres,
y tú puedes firmar los tuyos. La contraseña protege la clave privada.</source>
      <translation>With your key pair others can encrypt files only you can open,
and you can sign yours. The password protects the private key.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="347" />
      <source>Correo:</source>
      <translation>Email:</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="348" />
      <source>Contraseña:</source>
      <translation>Password:</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="349" />
      <source>Repítela:</source>
      <translation>Repeat it:</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="351" />
      <source>Crear</source>
      <translation>Create</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="357" />
      <source>Las contraseñas no coinciden o están vacías.</source>
      <translation>The passwords don't match or are empty.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="375" />
      <source>Cifrar</source>
      <translation>Encrypt</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="375" />
      <source>Hace falta GnuPG (gpg) para cifrar.</source>
      <translation>GnuPG (gpg) is needed to encrypt.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="381" />
      <source>archivo</source>
      <translation>archive</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="384" />
      <source>Comprimir y cifrar</source>
      <translation>Compress and encrypt</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="387" />
      <source>Cifrar «%1»</source>
      <translation>Encrypt “%1”</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="387" />
      <source>Cifrar %1 elementos</source>
      <translation>Encrypt %1 items</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="390" />
      <source>Guardar como:</source>
      <translation>Save as:</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="393" />
      <source>Con una contraseña</source>
      <translation>With a password</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="394" />
      <source>Para estas personas (con sus claves públicas)</source>
      <translation>For these people (with their public keys)</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="404" />
      <source>Mostrar</source>
      <translation>Show</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="412" />
      <source>Cifrado AES-256. Quien tenga la contraseña podrá abrirlo (también con Kleopatra o gpg).</source>
      <translation>AES-256 encryption. Anyone with the password can open it (also with Kleopatra or gpg).</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="422" />
      <source>Firmar con mi clave:</source>
      <translation>Sign with my key:</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="428" />
      <source>Importar clave…</source>
      <translation>Import key…</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="429" />
      <source>Crear mi par de claves…</source>
      <translation>Create my key pair…</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="447" />
      <source>  · tú</source>
      <translation>  · you</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="448" />
      <source>  · sin verificar</source>
      <translation>  · unverified</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="456" />
      <source>Aún no hay claves: crea la tuya o importa la de quien vaya a abrirlo.</source>
      <translation>No keys yet: create yours or import the one of whoever will open it.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="474" />
      <source>Importar clave pública</source>
      <translation>Import public key</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="474" />
      <source>Claves (*.asc *.gpg *.pgp *.key);;Todo (*)</source>
      <translation>Keys (*.asc *.gpg *.pgp *.key);;All (*)</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="498" />
      <source>Marca al menos una persona.</source>
      <translation>Tick at least one person.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="520" />
      <source>Descifrar</source>
      <translation>Decrypt</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="520" />
      <source>Hace falta GnuPG (gpg) para descifrar.</source>
      <translation>GnuPG (gpg) is needed to decrypt.</translation>
    </message>
    <message>
      <location filename="../src/crypto.cpp" line="526" />
      <source>Contraseña de «%1»:</source>
      <translation>Password for “%1”:</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="106" />
      <source>Duplicados en «%1»</source>
      <translation>Duplicates in “%1”</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="115" />
      <source>a partir de </source>
      <translation>from </translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="116" />
      <source>Buscar de nuevo</source>
      <translation>Search again</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="126" />
      <source>Modificado</source>
      <translation>Modified</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="132" />
      <source>Marcar todos menos el más antiguo</source>
      <translation>Tick all but the oldest</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="133" />
      <source>No marcar ninguno</source>
      <translation>Untick all</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="175" />
      <source>%1 archivo(s) movidos a la papelera</source>
      <translation>%1 file(s) moved to the trash</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="192" />
      <source>Buscando…</source>
      <translation>Searching…</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="206" />
      <source>Buscando… %1 archivos vistos</source>
      <translation>Searching… %1 files looked at</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="222" />
      <source>%1 copias · %2 cada una</source>
      <translation>%1 copies · %2 each</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="238" />
      <source>No hay archivos repetidos.</source>
      <translation>There are no repeated files.</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="239" />
      <source>%1 grupos de archivos iguales; quitando las copias se liberarían %2.</source>
      <translation>%1 groups of identical files; removing the copies would free %2.</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="279" />
      <source>Mover %1 a la papelera (%2)</source>
      <translation>Move %1 to the trash (%2)</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="279" />
      <source>Mover a la papelera</source>
      <translation>Move to Trash</translation>
    </message>
    <message>
      <location filename="../src/dupes.cpp" line="281" />
      <source>Deja al menos una copia de cada grupo sin marcar</source>
      <translation>Leave at least one copy of each group unticked</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="40" />
      <source>«%1»</source>
      <translation>“%1”</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="40" />
      <source>%1 elementos</source>
      <translation>%1 items</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="42" />
      <source>Copiando %1</source>
      <translation>Copying %1</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="43" />
      <source>Moviendo %1</source>
      <translation>Moving %1</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="44" />
      <source>Enlazando %1</source>
      <translation>Linking %1</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="45" />
      <source>Eliminando %1</source>
      <translation>Deleting %1</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="46" />
      <source>Vaciando la papelera</source>
      <translation>Emptying the trash</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="47" />
      <source>Restaurando %1</source>
      <translation>Restoring %1</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="115" />
      <source>No se puede copiar «%1» dentro de sí misma.</source>
      <translation>Can't copy “%1” into itself.</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="138" />
      <source>No se pudo crear el enlace a «%1»: %2</source>
      <translation>Couldn't create the link to “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="151" />
      <source>No se sabe de dónde vino «%1».</source>
      <translation>Don't know where “%1” came from.</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="161" />
      <source>No se pudo restaurar «%1»: %2</source>
      <translation>Couldn't restore “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="191" />
      <source>«%1» ya no existe.</source>
      <translation>“%1” no longer exists.</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="205" />
      <source>No se pudo mover «%1»: %2</source>
      <translation>Couldn't move “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="249" />
      <source>No se pudo escribir «%1»: %2</source>
      <translation>Couldn't write “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="272" />
      <source>No se puede reemplazar «%1»: contiene lo que se está copiando.</source>
      <translation>Can't replace “%1”: it contains what is being copied.</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="296" />
      <source>No se pudo leer «%1»: %2</source>
      <translation>Couldn't read “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="342" />
      <source>Error copiando «%1»: %2</source>
      <translation>Error copying “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="378" />
      <source>No se pudo copiar el enlace «%1»: %2</source>
      <translation>Couldn't copy the link “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="385" />
      <source>No se pudo crear «%1»: %2</source>
      <translation>Couldn't create “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="457" />
      <source>No se pudo eliminar «%1»: %2</source>
      <translation>Couldn't delete “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="462" />
      <source>«%1»: eso no se puede hacer en una carpeta de administrador.</source>
      <translation>“%1”: that cannot be done in an administrator folder.</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="622" />
      <source>Vaciar papelera</source>
      <translation>Empty Trash</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="622" />
      <source>¿Eliminar definitivamente todo lo que hay en la papelera?</source>
      <translation>Permanently delete everything in the trash?</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="662" />
      <source>No se pudo mover a la papelera «%1»: %2</source>
      <translation>Couldn't move “%1” to the trash: %2</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="687" />
      <source> (copia)</source>
      <translation> (copy)</translation>
    </message>
    <message>
      <location filename="../src/fileops.cpp" line="687" />
      <source> (copia %1)</source>
      <translation> (copy %1)</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="294" />
      <source>No tienes permiso para ver esta carpeta.</source>
      <translation>You don't have permission to view this folder.</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="295" />
      <source>No se puede abrir la carpeta: %1</source>
      <translation>Can't open the folder: %1</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="369" />
      <source>d MMM yyyy, HH:mm</source>
      <translation>MMM d, yyyy, h:mm AP</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="374" />
      <source>hoy, </source>
      <translation>today, </translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="374" />
      <source>HH:mm</source>
      <translation>h:mm AP</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="375" />
      <source>ayer, </source>
      <translation>yesterday, </translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="376" />
      <source>dddd, HH:mm</source>
      <translation>dddd, h:mm AP</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="377" />
      <source>d MMM</source>
      <translation>MMM d</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="378" />
      <source>d MMM yyyy</source>
      <translation>MMM d, yyyy</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="420" />
      <source>Carpeta</source>
      <translation>Folder</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1094" />
      <source>1 elemento</source>
      <translation>1 item</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1127" />
      <source>No tienes permiso para leer este archivo.</source>
      <translation>You do not have permission to read this file.</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1177" />
      <source>El nombre no puede contener «/».</source>
      <translation>The name can't contain “/”.</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1190" />
      <source>No se pudo renombrar: %1</source>
      <translation>Couldn't rename: %1</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1198" />
      <source>Ya existe «%1».</source>
      <translation>“%1” already exists.</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1221" />
      <source>Nombre</source>
      <translation>Name</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1222" />
      <source>Tamaño</source>
      <translation>Size</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1223" />
      <source>Ubicación</source>
      <translation>Location</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1223" />
      <source>Tipo</source>
      <translation>Type</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1225" />
      <source>Permisos</source>
      <translation>Permissions</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1226" />
      <source>Propietario</source>
      <translation>Owner</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1441" />
      <source>Carpetas</source>
      <translation>Folders</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1441" />
      <source>Imágenes</source>
      <translation>Pictures</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1441" />
      <source>Vídeos</source>
      <translation>Videos</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1441" />
      <source>Música</source>
      <translation>Music</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1442" />
      <source>Documentos</source>
      <translation>Documents</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1442" />
      <source>Hojas de cálculo</source>
      <translation>Spreadsheets</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1442" />
      <source>Presentaciones</source>
      <translation>Presentations</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1442" />
      <source>Código</source>
      <translation>Code</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1443" />
      <source>Comprimidos</source>
      <translation>Archives</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1443" />
      <source>Imágenes de disco</source>
      <translation>Disc images</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1443" />
      <source>Paquetes</source>
      <translation>Packages</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1443" />
      <source>Programas</source>
      <translation>Programs</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1444" />
      <source>Tipos de letra</source>
      <translation>Fonts</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1444" />
      <source>Bases de datos</source>
      <translation>Databases</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1444" />
      <source>Otros</source>
      <translation>Others</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1449" />
      <source>Hoy</source>
      <translation>Today</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1450" />
      <source>Ayer</source>
      <translation>Yesterday</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1451" />
      <source>Esta semana</source>
      <translation>This week</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1452" />
      <source>Este mes</source>
      <translation>This month</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1453" />
      <source>Este año</source>
      <translation>This year</translation>
    </message>
    <message>
      <location filename="../src/fsmodel.cpp" line="1454" />
      <source>Sin fecha</source>
      <translation>No date</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="82" />
      <source>git %1…</source>
      <translation>git %1…</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="88" />
      <source>git %1 falló</source>
      <translation>git %1 failed</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="119" />
      <source>No hay cambios.</source>
      <translation>No changes.</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="138" />
      <source>Historial del repositorio</source>
      <translation>Repository history</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="138" />
      <source>Historial de %1</source>
      <translation>History of %1</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="143" />
      <source>Versión</source>
      <translation>Version</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="143" />
      <source>Fecha</source>
      <translation>Date</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="143" />
      <source>Autor</source>
      <translation>Author</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="143" />
      <source>Descripción</source>
      <translation>Description</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="158" />
      <source>Restaurar esta versión…</source>
      <translation>Restore this version…</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="177" />
      <source>Restaurar esta versión</source>
      <translation>Restore this version</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="178" />
      <source>¿Volver «%1» a como estaba en %2 («%3»)? Los cambios sin confirmar del archivo se pierden.</source>
      <translation>Bring “%1” back to how it was in %2 (“%3”)? The file's uncommitted changes are lost.</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="181" />
      <source>«%1» restaurado a %2</source>
      <translation>“%1” restored to %2</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="207" />
      <source>Confirmar cambios</source>
      <translation>Commit changes</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="210" />
      <source>No hay nada que confirmar.</source>
      <translation>Nothing to commit.</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="210" />
      <source>Archivos que entran en la confirmación:</source>
      <translation>Files going into the commit:</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="213" />
      <source>nuevo</source>
      <translation>new</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="213" />
      <source>borrado</source>
      <translation>deleted</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="213" />
      <source>renombrado</source>
      <translation>renamed</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="214" />
      <source>modificado</source>
      <translation>modified</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="221" />
      <source>Mensaje:</source>
      <translation>Message:</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="225" />
      <source>Corregir la última confirmación (amend)</source>
      <translation>Amend the last commit</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="231" />
      <source>Confirmar</source>
      <translation>Commit</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="236" />
      <source>Escribe un mensaje que explique los cambios.</source>
      <translation>Write a message explaining the changes.</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="257" />
      <source>Cambios confirmados</source>
      <translation>Changes committed</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="316" />
      <source>Ver cambios</source>
      <translation>Show changes</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="317" />
      <source>Cambios en %1</source>
      <translation>Changes in %1</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="320" />
      <source>Añadir al índice (git add)</source>
      <translation>Stage (git add)</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="321" />
      <source>Añadido al índice: %1</source>
      <translation>Staged: %1</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="323" />
      <source>Quitar del índice</source>
      <translation>Unstage</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="324" />
      <source>Quitado del índice: %1</source>
      <translation>Unstaged: %1</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="326" />
      <source>Descartar cambios (restaurar)…</source>
      <translation>Discard changes (restore)…</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="328" />
      <source>%1 no está en ninguna versión confirmada: descartar sus cambios lo borra del disco. Para conservarlo y sacarlo de git, usa «Quitar del índice». ¿Borrarlo?</source>
      <translation>%1 is not in any committed version: discarding its changes deletes it from disk. To keep it and take it out of git, use “Unstage”. Delete it?</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="331" />
      <source>¿Volver %1 a la última versión confirmada? Los cambios sin confirmar se pierden.</source>
      <translation>Bring %1 back to the last committed version? Uncommitted changes are lost.</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="332" />
      <source>Descartar cambios</source>
      <translation>Discard changes</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="334" />
      <source>Restaurado: %1</source>
      <translation>Restored: %1</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="337" />
      <source>Resolver con mi versión</source>
      <translation>Resolve using mine</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="339" />
      <source>Conflicto resuelto con tu versión</source>
      <translation>Conflict resolved with your version</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="343" />
      <source>Resolver con la versión de ellos</source>
      <translation>Resolve using theirs</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="345" />
      <source>Conflicto resuelto con su versión</source>
      <translation>Conflict resolved with their version</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="351" />
      <source>Historial…</source>
      <translation>History…</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="353" />
      <source>Quién cambió cada línea (blame)</source>
      <translation>Who changed each line (blame)</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="354" />
      <source>Autoría de «%1»</source>
      <translation>Blame of “%1”</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="358" />
      <source>Ignorar (añadir a .gitignore)</source>
      <translation>Ignore (add to .gitignore)</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="370" />
      <source>Añadido a .gitignore: %1</source>
      <translation>Added to .gitignore: %1</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="373" />
      <source>Dejar de seguir (sin borrarlo)</source>
      <translation>Stop tracking (keep the file)</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="374" />
      <source>Ya no se sigue: %1</source>
      <translation>No longer tracked: %1</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="381" />
      <source>Confirmar cambios (commit)…</source>
      <translation>Commit changes…</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="383" />
      <source>Traer cambios (pull)</source>
      <translation>Pull</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="383" />
      <source>Traídos los cambios</source>
      <translation>Changes pulled</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="384" />
      <source>Enviar cambios (push)</source>
      <translation>Push</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="386" />
      <source>git push…</source>
      <translation>git push…</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="389" />
      <source>Cambios enviados</source>
      <translation>Changes pushed</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="393" />
      <source>Rama «%1» enviada</source>
      <translation>Branch “%1” pushed</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="396" />
      <source>git push falló</source>
      <translation>git push failed</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="400" />
      <source>Actualizar remotos (fetch)</source>
      <translation>Fetch remotes</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="400" />
      <source>Remotos actualizados</source>
      <translation>Remotes fetched</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="403" />
      <source>Rama</source>
      <translation>Branch</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="403" />
      <source>Rama: %1</source>
      <translation>Branch: %1</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="405" />
      <source>Ahora en la rama «%1»</source>
      <translation>Now on branch “%1”</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="410" />
      <source>Nueva rama…</source>
      <translation>New branch…</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="412" />
      <source>Nueva rama</source>
      <translation>New branch</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="412" />
      <source>Nombre de la rama:</source>
      <translation>Branch name:</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="413" />
      <source>Creada la rama «%1»</source>
      <translation>Created branch “%1”</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="416" />
      <source>Guardar cambios aparte (stash)</source>
      <translation>Stash changes</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="417" />
      <source>Cambios guardados aparte</source>
      <translation>Changes stashed</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="419" />
      <source>Recuperar lo guardado (stash pop)</source>
      <translation>Pop stash</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="419" />
      <source>Cambios recuperados</source>
      <translation>Stash popped</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="421" />
      <source>Historial del repositorio…</source>
      <translation>Repository history…</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="423" />
      <source>Abrir lazygit</source>
      <translation>Open lazygit</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="429" />
      <source>Crear repositorio git aquí</source>
      <translation>Create git repository here</translation>
    </message>
    <message>
      <location filename="../src/gitmenu.cpp" line="430" />
      <source>Repositorio git creado</source>
      <translation>Git repository created</translation>
    </message>
    <message>
      <location filename="../src/jump.cpp" line="53" />
      <source>Ir a una carpeta</source>
      <translation>Go to a Folder</translation>
    </message>
    <message>
      <location filename="../src/jump.cpp" line="57" />
      <source>Escribe partes de la ruta, p. ej. «luna src»</source>
      <translation>Type parts of the path, e.g. “luna src”</translation>
    </message>
    <message>
      <location filename="../src/jump.cpp" line="63" />
      <source>Carpetas frecuentes de zoxide y tus marcadores  ·  Intro abre  ·  Esc cierra</source>
      <translation>Frequent folders from zoxide and your bookmarks  ·  Enter opens  ·  Esc closes</translation>
    </message>
    <message>
      <location filename="../src/jump.cpp" line="64" />
      <source>Tus marcadores (instala zoxide para recordar las carpetas que visitas)</source>
      <translation>Your bookmarks (install zoxide to remember the folders you visit)</translation>
    </message>
    <message>
      <location filename="../src/jump.cpp" line="144" />
      <source>Sin coincidencias</source>
      <translation>No matches</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="187" />
      <source>Buscar (Ctrl+F)</source>
      <translation>Search (Ctrl+F)</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="200" />
      <source>Modo de vista</source>
      <translation>View Mode</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="204" />
      <source>Iconos</source>
      <translation>Icons</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="204" />
      <source>Compacta</source>
      <translation>Compact</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="204" />
      <source>Lista</source>
      <translation>List</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="204" />
      <source>Lista detallada</source>
      <translation>Detailed List</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="204" />
      <source>Árbol</source>
      <translation>Tree</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="204" />
      <source>Columnas</source>
      <translation>Columns</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="220" />
      <source>Iconos más grandes</source>
      <translation>Larger Icons</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="221" />
      <source>Iconos más pequeños</source>
      <translation>Smaller Icons</translation>
    </message>
    <message>
      <location filename="../crates/luna-ui/src/statusbar.rs" line="139" />
      <source>Restablecer al 100 %</source>
      <translation>Reset to 100%</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="222" />
      <source>Mostrar archivos ocultos</source>
      <translation>Show Hidden Files</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="230" />
      <source>Vista dividida (F3)</source>
      <translation>Split View (F3)</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="236" />
      <source>Barra lateral (F9)</source>
      <translation>Sidebar (F9)</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="249" />
      <source>Menú de Luna</source>
      <translation>Luna menu</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="255" />
      <source>Ventana nueva</source>
      <translation>New Window</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="256" />
      <source>Pestaña nueva</source>
      <translation>New Tab</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="257" />
      <source>Nueva carpeta</source>
      <translation>New Folder</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="259" />
      <source>Deshacer</source>
      <translation>Undo</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="260" />
      <source>Rehacer</source>
      <translation>Redo</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="274" />
      <source>Ir a la papelera</source>
      <translation>Go to Trash</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="275" />
      <source>Recientes</source>
      <translation>Recent</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="276" />
      <source>Destacados</source>
      <translation>Starred</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="277" />
      <source>Ir a una carpeta…</source>
      <translation>Go to a Folder…</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="278" />
      <source>Conectar a un servidor…</source>
      <translation>Connect to Server…</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="280" />
      <source>Barra superior…</source>
      <translation>Top Bar…</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="281" />
      <source>Ajustes</source>
      <translation>Settings</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="282" />
      <source>Atajos de teclado</source>
      <translation>Keyboard Shortcuts</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="283" />
      <source>Acerca de Luna</source>
      <translation>About Luna</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="348" />
      <source>Terminal (F4)</source>
      <translation>Terminal (F4)</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="480" />
      <source>Cerrar pestaña (Ctrl+W)</source>
      <translation>Close Tab (Ctrl+W)</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="549" />
      <source>Añadido a marcadores: %1</source>
      <translation>Added to bookmarks: %1</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="729" />
      <source>Atrás</source>
      <translation>Back</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="729" />
      <source>Adelante</source>
      <translation>Forward</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="729" />
      <source>Subir</source>
      <translation>Up</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="729" />
      <source>Buscar</source>
      <translation>Search</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="769" />
      <source>Estilo de la barra</source>
      <translation>Bar Style</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="770" />
      <source>Solo iconos</source>
      <translation>Icons Only</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="770" />
      <source>Iconos y texto</source>
      <translation>Icons and Text</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="770" />
      <source>Iconos juntos</source>
      <translation>Grouped Icons</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="779" />
      <source>Tamaño de los iconos</source>
      <translation>Icon Size</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="780" />
      <source>Pequeños</source>
      <translation>Small</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="780" />
      <source>Medianos</source>
      <translation>Medium</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="780" />
      <source>Grandes</source>
      <translation>Large</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="789" />
      <source>Botones</source>
      <translation>Buttons</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="791" />
      <source>Carpeta superior</source>
      <translation>Parent Folder</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="803" />
      <source>Ordenar y agrupar botones…</source>
      <translation>Arrange and Group Buttons…</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="805" />
      <source>Barra superior</source>
      <translation>Top Bar</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="940" />
      <source>%1 de %2</source>
      <translation>%1 of %2</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="948" />
      <source>Ya existe «%1»</source>
      <translation>“%1” already exists</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="949" />
      <source>En el destino ya hay un elemento llamado «%1».</source>
      <translation>There is already an item called “%1” at the destination.</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="951" />
      <source>Nuevo: %1, %2
Existente: %3, %4</source>
      <translation>New: %1, %2
Existing: %3, %4</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="952" />
      <source>d MMM yyyy HH:mm</source>
      <translation>MMM d, yyyy h:mm AP</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="955" />
      <source>Omitir</source>
      <translation>Skip</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="956" />
      <source>Mantener ambos</source>
      <translation>Keep Both</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="958" />
      <source>Hacer lo mismo con los demás conflictos</source>
      <translation>Do the same for the other conflicts</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="969" />
      <source>Hubo problemas</source>
      <translation>There were problems</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="970" />
      <source>
… y %1 más</source>
      <translation>
… and %1 more</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1072" />
      <source>Modo de vista: </source>
      <translation>View mode: </translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1089" />
      <source>Conectando con %1…</source>
      <translation>Connecting to %1…</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1105" />
      <source>Alt+← / Alt+→ / Alt+↑</source>
      <translation>Alt+← / Alt+→ / Alt+↑</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1105" />
      <source>Atrás / adelante / carpeta superior</source>
      <translation>Back / forward / parent folder</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1105" />
      <source>Retroceso</source>
      <translation>Backspace</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1106" />
      <source>Escribir una ruta</source>
      <translation>Type a path</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1106" />
      <source>Ir a una carpeta (zoxide y marcadores)</source>
      <translation>Go to a folder (zoxide and bookmarks)</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1106" />
      <source>Ctrl+F o escribir</source>
      <translation>Ctrl+F or start typing</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1106" />
      <source>Filtrar; Intro busca en subcarpetas</source>
      <translation>Filter; Enter searches subfolders</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1107" />
      <source>Ctrl+T / Ctrl+W</source>
      <translation>Ctrl+T / Ctrl+W</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1107" />
      <source>Abrir / cerrar pestaña</source>
      <translation>Open / close tab</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1107" />
      <source>Siguiente pestaña</source>
      <translation>Next tab</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1108" />
      <source>Vista dividida / cambiar de panel</source>
      <translation>Split view / switch pane</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1108" />
      <source>Barra lateral</source>
      <translation>Sidebar</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1109" />
      <source>Ctrl+1 … Ctrl+6</source>
      <translation>Ctrl+1 … Ctrl+6</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1109" />
      <source>Iconos, compacta, lista, detallada, árbol, columnas</source>
      <translation>Icons, compact, list, detailed, tree, columns</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1109" />
      <source>Ctrl + rueda, Ctrl+/−</source>
      <translation>Ctrl + wheel, Ctrl+/−</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1110" />
      <source>Mostrar ocultos</source>
      <translation>Show hidden files</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1110" />
      <source>Renombrar (en lote si hay varios)</source>
      <translation>Rename (batch if several)</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1111" />
      <source>Supr / Mayús+Supr</source>
      <translation>Del / Shift+Del</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1111" />
      <source>Papelera / eliminar definitivamente</source>
      <translation>Trash / delete permanently</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1111" />
      <source>Ctrl+C / X / V</source>
      <translation>Ctrl+C / X / V</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1111" />
      <source>Copiar / cortar / pegar</source>
      <translation>Copy / cut / paste</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1112" />
      <source>Ctrl+Mayús+N</source>
      <translation>Ctrl+Shift+N</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1112" />
      <source>Alt+Intro</source>
      <translation>Alt+Enter</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1112" />
      <source>Propiedades</source>
      <translation>Properties</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1112" />
      <source>Terminal integrado</source>
      <translation>Docked terminal</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1112" />
      <source>Mayús+F4</source>
      <translation>Shift+F4</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1112" />
      <source>Terminal aparte</source>
      <translation>Separate terminal</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1113" />
      <source>Ctrl+Z / Ctrl+Mayús+Z</source>
      <translation>Ctrl+Z / Ctrl+Shift+Z</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1113" />
      <source>Deshacer / rehacer</source>
      <translation>Undo / redo</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1114" />
      <source>Añadir a marcadores</source>
      <translation>Add to Bookmarks</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1114" />
      <source>Arrastrar + Ctrl / Mayús / ambos</source>
      <translation>Drag + Ctrl / Shift / both</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1114" />
      <source>Copiar / mover / enlazar</source>
      <translation>Copy / move / link</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1127" />
      <source>&lt;h2&gt;Luna&lt;/h2&gt;Explorador de archivos para Omarchy.&lt;br&gt;Llamado así por Luna, la gata siamesa. 🐾</source>
      <translation>&lt;h2&gt;Luna&lt;/h2&gt;File manager for Omarchy.&lt;br&gt;Named after Luna, the Siamese cat. 🐾</translation>
    </message>
    <message>
      <location filename="../src/mainwindow.cpp" line="1128" />
      <source>C++ y Qt 6 · metadatos con FFmpeg y exiv2 · miniaturas con ffmpegthumbnailer y poppler</source>
      <translation>C++ and Qt 6 · metadata with FFmpeg and exiv2 · thumbnails with ffmpegthumbnailer and poppler</translation>
    </message>
    <message>
      <location filename="../src/office.cpp" line="91" />
      <source>LibreOffice tardó demasiado.</source>
      <translation>LibreOffice took too long.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="98" />
      <source>Vacía</source>
      <translation>Empty</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="310" />
      <source>Papelera: los elementos se pueden restaurar a su ubicación original.</source>
      <translation>Trash: items can be restored to their original location.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="424" />
      <source>Filtrar por nombre (Intro busca en subcarpetas)</source>
      <translation>Filter by name (Enter searches subfolders)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="428" />
      <source>Subcarpetas</source>
      <translation>Subfolders</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="431" />
      <source>Buscar también dentro de las subcarpetas</source>
      <translation>Also search inside subfolders</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="434" />
      <source>Contenido</source>
      <translation>Contents</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="436" />
      <source>Buscar el texto dentro de los archivos (incluye subcarpetas)</source>
      <translation>Search for the text inside the files (includes subfolders)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="440" />
      <source>Filtros</source>
      <translation>Filters</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="442" />
      <source>Filtrar por fecha de modificación y tamaño</source>
      <translation>Filter by modification date and size</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="457" />
      <source>En cualquier fecha</source>
      <translation>Any date</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="457" />
      <source>Últimos 7 días</source>
      <translation>Last 7 days</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="457" />
      <source>Últimos 30 días</source>
      <translation>Last 30 days</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="458" />
      <source>Cualquier tamaño</source>
      <translation>Any size</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="458" />
      <source>Menos de 1 MB</source>
      <translation>Less than 1 MB</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="458" />
      <source>Más de 1 MB</source>
      <translation>More than 1 MB</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="458" />
      <source>Más de 100 MB</source>
      <translation>More than 100 MB</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="458" />
      <source>Más de 1 GB</source>
      <translation>More than 1 GB</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="491" />
      <source>Texto que contienen los archivos (aquí y en subcarpetas)</source>
      <translation>Text the files contain (here and in subfolders)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="518" />
      <source>%1 resultados</source>
      <translation>%1 results</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="518" />
      <source>Buscando… %1 resultados</source>
      <translation>Searching… %1 results</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="668" />
      <source>Eso no está disponible en una carpeta de administrador.</source>
      <translation>That is not available in an administrator folder.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="677" />
      <source>Copiando «%1» para abrirlo…</source>
      <translation>Copying “%1” to open it…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="678" />
      <source>Copiando %1 archivos para abrirlos…</source>
      <translation>Copying %1 files to open them…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="680" />
      <source>No hay sitio para la copia temporal.</source>
      <translation>There is no room for the temporary copy.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="699" />
      <source>Abierto como copia de solo lectura: lo que cambies no llega a la carpeta de administrador.</source>
      <translation>Opened as a read-only copy: changes do not reach the administrator folder.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1020" />
      <source>sin rama</source>
      <translation>no branch</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1024" />
      <source>sin cambios</source>
      <translation>no changes</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1025" />
      <source>1 cambio</source>
      <translation>1 change</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1026" />
      <source>%1 cambios</source>
      <translation>%1 changes</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1080" />
      <source>/…/</source>
      <translation>/…/</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1167" />
      <source>Archivo ejecutable</source>
      <translation>Executable File</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1168" />
      <source>«%1» es un programa. ¿Qué quieres hacer?</source>
      <translation>“%1” is a program. What do you want to do?</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1169" />
      <source>Ejecutar</source>
      <translation>Run</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1170" />
      <source>Ejecutar en terminal</source>
      <translation>Run in Terminal</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1287" />
      <source>Imagen</source>
      <translation>Image</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1301" />
      <source>%1 (%2 con errores)</source>
      <translation>%1 (%2 with errors)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1318" />
      <source>Imagen girada</source>
      <translation>Image rotated</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1318" />
      <source>%1 imágenes giradas</source>
      <translation>%1 images rotated</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1320" />
      <source>Girar a la derecha</source>
      <translation>Rotate Right</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1321" />
      <source>Girar a la izquierda</source>
      <translation>Rotate Left</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1324" />
      <source>Reducir tamaño (copia)</source>
      <translation>Reduce Size (copy)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1326" />
      <source>Máximo 3840 px (4K)</source>
      <translation>Maximum 3840 px (4K)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1326" />
      <source>Máximo 1920 px</source>
      <translation>Maximum 1920 px</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1327" />
      <source>Máximo 1280 px</source>
      <translation>Maximum 1280 px</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1327" />
      <source>La mitad (50 %)</source>
      <translation>Half (50 %)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1335" />
      <source>Copia reducida creada</source>
      <translation>Reduced copy created</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1335" />
      <source>%1 copias reducidas creadas</source>
      <translation>%1 reduced copies created</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1338" />
      <source>Convertir a (copia)</source>
      <translation>Convert to (copy)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1349" />
      <source>Imagen convertida a %1</source>
      <translation>Image converted to %1</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1350" />
      <source>%1 imágenes convertidas a %2</source>
      <translation>%1 images converted to %2</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1360" />
      <source>Abrir en el escritorio</source>
      <translation>Open on Workspace</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1380" />
      <source>Escritorio %1  ·  %2</source>
      <translation>Workspace %1  ·  %2</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1380" />
      <source>1 ventana</source>
      <translation>1 window</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1380" />
      <source>%1 ventanas</source>
      <translation>%1 windows</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1385" />
      <source>Escritorio nuevo (%1)</source>
      <translation>New workspace (%1)</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1392" />
      <source>Abrir con</source>
      <translation>Open With</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1405" />
      <source>Otra aplicación…</source>
      <translation>Other Application…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1412" />
      <source>Mover a</source>
      <translation>Move To</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1412" />
      <source>Copiar a</source>
      <translation>Copy To</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1424" />
      <source>Otro panel: %1</source>
      <translation>Other pane: %1</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1434" />
      <source>Carpeta personal</source>
      <translation>Home</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1436" />
      <source>Descargas</source>
      <translation>Downloads</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1438" />
      <source>Escritorio</source>
      <translation>Desktop</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1457" />
      <source>Elegir carpeta…</source>
      <translation>Choose Folder…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1467" />
      <source>Mover %1 elemento(s) a…</source>
      <translation>Move %1 item(s) to…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1467" />
      <source>Copiar %1 elemento(s) a…</source>
      <translation>Copy %1 item(s) to…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1471" />
      <source>Mover aquí</source>
      <translation>Move Here</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1471" />
      <source>Copiar aquí</source>
      <translation>Copy Here</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1473" />
      <source>Buscar en:</source>
      <translation>Look in:</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1474" />
      <source>Carpeta:</source>
      <translation>Folder:</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1483" />
      <source>Mover</source>
      <translation>Move</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1483" />
      <source>Copiar</source>
      <translation>Copy</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1483" />
      <source>No se puede meter «%1» dentro de sí misma.</source>
      <translation>Can't put “%1” inside itself.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1493" />
      <source>%1 %2 elemento(s) a %3</source>
      <translation>%1 %2 item(s) to %3</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1493" />
      <source>Moviendo</source>
      <translation>Moving</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1493" />
      <source>Copiando</source>
      <translation>Copying</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1540" />
      <source>Renombrar</source>
      <translation>Rename</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1540" />
      <source>No se pudieron renombrar:
</source>
      <translation>Couldn't rename:
</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1555" />
      <source>No se pudo crear la carpeta: %1</source>
      <translation>Could not create the folder: %1</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1560" />
      <source>No se pudo crear la carpeta (¿sin permisos?).</source>
      <translation>Couldn't create the folder (no permission?).</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1573" />
      <source>Archivo nuevo.txt</source>
      <translation>New file.txt</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1577" />
      <source>No se pudo crear el archivo: %1</source>
      <translation>Could not create the file: %1</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1583" />
      <source>No se pudo crear el archivo (¿sin permisos?).</source>
      <translation>Couldn't create the file (no permission?).</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1598" />
      <source>%1 elemento(s) copiados al portapapeles</source>
      <translation>%1 item(s) copied to the clipboard</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1606" />
      <source>%1 elemento(s) cortados</source>
      <translation>%1 item(s) cut</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1633" />
      <source>Papelera</source>
      <translation>Trash</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1633" />
      <source>¿Mover %1 elemento(s) a la papelera?</source>
      <translation>Move %1 item(s) to the trash?</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1637" />
      <source>

¿Eliminarlos definitivamente?</source>
      <translation>

Delete them permanently?</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1640" />
      <source>%1 elemento(s) movidos a la papelera</source>
      <translation>%1 item(s) moved to the trash</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1650" />
      <source>Eliminar definitivamente</source>
      <translation>Delete Permanently</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1651" />
      <source>¿Eliminar definitivamente «%1»? No se puede deshacer.</source>
      <translation>Permanently delete “%1”? This can't be undone.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1652" />
      <source>¿Eliminar definitivamente %1 elementos? No se puede deshacer.</source>
      <translation>Permanently delete %1 items? This can't be undone.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1721" />
      <source>Ruta copiada</source>
      <translation>Path copied</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1740" />
      <source>Comprimir</source>
      <translation>Compress</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1740" />
      <source>Formato de «%1»:</source>
      <translation>Format for “%1”:</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1762" />
      <source>Creado «%1»</source>
      <translation>Created “%1”</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1762" />
      <source>Error al comprimir</source>
      <translation>Error compressing</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1768" />
      <source>Comprimiendo…</source>
      <translation>Compressing…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1778" />
      <source>Falta el programa «%1»: instálalo para usar esto.</source>
      <translation>The program “%1” is missing: install it to use this.</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1802" />
      <source>Extraído en «%1»</source>
      <translation>Extracted to “%1”</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1802" />
      <source>Error al extraer</source>
      <translation>Error extracting</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1806" />
      <source>Extrayendo…</source>
      <translation>Extracting…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1825" />
      <source>Cifrando…</source>
      <translation>Encrypting…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1887" />
      <source>hoy</source>
      <translation>today</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1887" />
      <source>7 días</source>
      <translation>7 days</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1887" />
      <source>30 días</source>
      <translation>30 days</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1887" />
      <source>este año</source>
      <translation>this year</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1892" />
      <source>Filtros: </source>
      <translation>Filters: </translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1936" />
      <source>Cargando…</source>
      <translation>Loading…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1948" />
      <source>«%1» seleccionado</source>
      <translation>“%1” selected</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1949" />
      <source>%1 de %2 seleccionados</source>
      <translation>%1 of %2 selected</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="1984" />
      <source>fotos </source>
      <translation>photos </translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2018" />
      <source>  ·  modificado </source>
      <translation>  ·  modified </translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2022" />
      <source>  ·  %1 libres</source>
      <translation>  ·  %1 free</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2031" />
      <source>Sin resultados</source>
      <translation>No results</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2032" />
      <source>Nada coincide con «%1»</source>
      <translation>Nothing matches “%1”</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2033" />
      <source>Nada coincide con los filtros</source>
      <translation>Nothing matches the filters</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2034" />
      <source>No has abierto archivos últimamente</source>
      <translation>You haven't opened any files lately</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2035" />
      <source>Nada destacado todavía: clic derecho → Destacar</source>
      <translation>Nothing starred yet: right-click → Star</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2036" />
      <source>Nada lleva esta etiqueta: clic derecho → Etiqueta</source>
      <translation>Nothing has this label: right click → Label</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2037" />
      <source>La papelera está vacía</source>
      <translation>The trash is empty</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2038" />
      <source>Carpeta vacía</source>
      <translation>Empty folder</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2050" />
      <source>Abrir como administrador</source>
      <translation>Open as Administrator</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2050" />
      <source>Volver a intentarlo</source>
      <translation>Try Again</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2077" />
      <source>Abrir en pestaña nueva</source>
      <translation>Open in New Tab</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2078" />
      <source>Abrir en el otro panel</source>
      <translation>Open in Other Pane</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2080" />
      <source>Abrir una copia de solo lectura</source>
      <translation>Open a Read-Only Copy</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2081" />
      <source>Vista previa</source>
      <translation>Preview</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2084" />
      <source>Cortar</source>
      <translation>Cut</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2087" />
      <source>Pegar dentro</source>
      <translation>Paste Into</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2094" />
      <source>Copiar ruta</source>
      <translation>Copy Path</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2098" />
      <source>Renombrar…</source>
      <translation>Rename…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2127" />
      <source>Acciones</source>
      <translation>Actions</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2141" />
      <source>Ninguna para esto</source>
      <translation>None for this</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2143" />
      <source>Abrir la carpeta de acciones</source>
      <translation>Open the actions folder</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2150" />
      <source>Etiqueta</source>
      <translation>Label</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2161" />
      <source>Quitar etiqueta</source>
      <translation>Remove label</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2188" />
      <source>Restaurar</source>
      <translation>Restore</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2200" />
      <source>Abrir terminal aquí</source>
      <translation>Open Terminal Here</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2201" />
      <source>Reproducir en Sonata</source>
      <translation>Play in Sonata</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2203" />
      <source>Ver qué ocupa espacio</source>
      <translation>See What Takes Up Space</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2205" />
      <source>Buscar duplicados…</source>
      <translation>Find duplicates…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2211" />
      <source>Abrir con %1</source>
      <translation>Open With %1</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2232" />
      <source>Abrir la carpeta que lo contiene</source>
      <translation>Open Containing Folder</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2237" />
      <source>Quitar de destacados</source>
      <translation>Remove from Starred</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2238" />
      <source>Destacar</source>
      <translation>Star</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2244" />
      <source>Renombrar en lote…</source>
      <translation>Batch Rename…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2250" />
      <source>Extraer aquí</source>
      <translation>Extract Here</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2251" />
      <source>Comprimir…</source>
      <translation>Compress…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2255" />
      <source>Descifrar aquí</source>
      <translation>Decrypt here</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2256" />
      <source>Comprimir y cifrar…</source>
      <translation>Compress and encrypt…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2258" />
      <source>Crear enlace</source>
      <translation>Create Link</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2279" />
      <source>Nuevo archivo vacío</source>
      <translation>New Empty File</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2280" />
      <source>Pegar</source>
      <translation>Paste</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2282" />
      <source>Copiar ruta de la carpeta</source>
      <translation>Copy Folder Path</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2283" />
      <source>Actualizar</source>
      <translation>Reload</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2284" />
      <source>Salir del modo administrador</source>
      <translation>Leave Administrator Mode</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2292" />
      <source>Reproducir la carpeta en Sonata</source>
      <translation>Play Folder in Sonata</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2297" />
      <source>Comparar con el otro panel…</source>
      <translation>Compare with the other pane…</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2307" />
      <source>Seleccionar todo</source>
      <translation>Select All</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2309" />
      <source>Vista</source>
      <translation>View</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2321" />
      <source>Ordenar por</source>
      <translation>Sort By</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2322" />
      <source>Fecha de modificación</source>
      <translation>Modification Date</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2332" />
      <source>Descendente</source>
      <translation>Descending</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2338" />
      <source>Carpetas primero</source>
      <translation>Folders First</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2345" />
      <source>Agrupar por</source>
      <translation>Group by</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2346" />
      <source>Sin agrupar</source>
      <translation>Not grouped</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2364" />
      <source>Añadir carpeta a marcadores</source>
      <translation>Add Folder to Bookmarks</translation>
    </message>
    <message>
      <location filename="../src/pane.cpp" line="2366" />
      <source>Propiedades de la carpeta</source>
      <translation>Folder Properties</translation>
    </message>
    <message>
      <location filename="../src/pathbar.cpp" line="45" />
      <source>Ruta o dirección (sftp://usuario@servidor, smb://, ftp://)</source>
      <translation>Path or address (sftp://user@server, smb://, ftp://)</translation>
    </message>
    <message>
      <location filename="../src/pathbar.cpp" line="51" />
      <source>Conectar a un servidor (SSH, FTP, SMB…)</source>
      <translation>Connect to a server (SSH, FTP, SMB…)</translation>
    </message>
    <message>
      <location filename="../src/pathbar.cpp" line="76" />
      <source>Mostrar la ruta como botones</source>
      <translation>Show the path as buttons</translation>
    </message>
    <message>
      <location filename="../src/pathbar.cpp" line="76" />
      <source>Escribir la ruta (Ctrl+L)</source>
      <translation>Type the path (Ctrl+L)</translation>
    </message>
    <message>
      <location filename="../src/pathbar.cpp" line="218" />
      <source>Administrador</source>
      <translation>Administrator</translation>
    </message>
    <message>
      <location filename="../src/places.cpp" line="33" />
      <source>/ (administrador)</source>
      <translation>/ (administrator)</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="189" />
      <source>←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar</source>
      <translation>←/→ previous and next  ·  Enter open  ·  Space or Esc close</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="219" />
      <source>Pausa (P)</source>
      <translation>Pause (P)</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="220" />
      <source>Fragmento de %1 a %2</source>
      <translation>Fragment from %1 to %2</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="222" />
      <source>P pausa  ·  ←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar</source>
      <translation>P pause  ·  ←/→ previous and next  ·  Enter open  ·  Space or Esc close</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="241" />
      <source>Escuchar otra vez (P)</source>
      <translation>Listen again (P)</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="242" />
      <source>Seguir (P)</source>
      <translation>Resume (P)</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="247" />
      <source>%1 · fragmento %2–%3</source>
      <translation>%1 · fragment %2–%3</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="283" />
      <source>modificado </source>
      <translation>modified </translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="350" />
      <source>Instala LibreOffice para ver las páginas</source>
      <translation>Install LibreOffice to see the pages</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="353" />
      <source>Preparando las páginas con LibreOffice…</source>
      <translation>Preparing the pages with LibreOffice…</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="364" />
      <source>LibreOffice no pudo abrirlo</source>
      <translation>LibreOffice couldn't open it</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="375" />
      <source>Leyendo el contenido…</source>
      <translation>Reading the contents…</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="395" />
      <source>

… (solo los primeros 512 KB)</source>
      <translation>

… (first 512 KB only)</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="443" />
      <source>No se puede mostrar (¿protegido?)</source>
      <translation>Can't display it (protected?)</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="447" />
      <source>Página %1 de %2  ·  RePág/AvPág para pasar</source>
      <translation>Page %1 of %2  ·  PgUp/PgDn to turn</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="454" />
      <source>Comprimido cifrado: hace falta la contraseña para ver su contenido</source>
      <translation>Encrypted archive: the password is needed to see its contents</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="455" />
      <source>No se puede leer el contenido.</source>
      <translation>Can't read the contents.</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="513" />
      <source>1 archivo</source>
      <translation>1 file</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="513" />
      <source>%1 archivos</source>
      <translation>%1 files</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="514" />
      <source>1 carpeta</source>
      <translation>1 folder</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="514" />
      <source>%1 carpetas</source>
      <translation>%1 folders</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="515" />
      <source>%1 sin comprimir</source>
      <translation>%1 uncompressed</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="516" />
      <source>solo los primeros %1</source>
      <translation>only the first %1</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="517" />
      <source>🔒 con contraseña</source>
      <translation>🔒 password-protected</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="518" />
      <source>Doble clic abre un archivo sin extraer el resto</source>
      <translation>Double-click opens a file without extracting the rest</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="529" />
      <source>No se pudo extraer: %1</source>
      <translation>Couldn't extract: %1</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="529" />
      <source>no hay sitio para la copia temporal</source>
      <translation>there is no room for the temporary copy</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="533" />
      <source>Extrayendo «%1»…</source>
      <translation>Extracting “%1”…</translation>
    </message>
    <message>
      <location filename="../src/preview.cpp" line="547" />
      <source>Abierto «%1» (copia temporal)</source>
      <translation>Opened “%1” (temporary copy)</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="82" />
      <source>desconocida</source>
      <translation>unknown</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="83" />
      <source>dddd, d 'de' MMMM 'de' yyyy, HH:mm:ss</source>
      <translation>dddd, MMMM d, yyyy, h:mm:ss AP</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="162" />
      <source>Formato</source>
      <translation>Format</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="164" />
      <source>Dimensiones</source>
      <translation>Dimensions</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="164" />
      <source> píxeles</source>
      <translation> pixels</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="165" />
      <source>Fotogramas</source>
      <translation>Frames</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="209" />
      <source>Título</source>
      <translation>Title</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="210" />
      <source>Artista</source>
      <translation>Artist</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="211" />
      <source>Álbum</source>
      <translation>Album</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="212" />
      <source>Artista del álbum</source>
      <translation>Album Artist</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="219" />
      <source> de </source>
      <translation> of </translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="220" />
      <source>Pista</source>
      <translation>Track</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="221" />
      <source>Género</source>
      <translation>Genre</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="225" />
      <source>Año</source>
      <translation>Year</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="227" />
      <source>Compositor</source>
      <translation>Composer</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="228" />
      <source>Contenedor</source>
      <translation>Container</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="229" />
      <source>Duración</source>
      <translation>Duration</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="230" />
      <source>Tasa de bits total</source>
      <translation>Overall Bit Rate</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="234" />
      <source>Fecha de codificación</source>
      <translation>Encoded Date</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="234" />
      <source>d 'de' MMMM 'de' yyyy, HH:mm:ss</source>
      <translation>MMMM d, yyyy, h:mm:ss AP</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="238" />
      <source>Aplicación</source>
      <translation>Application</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="239" />
      <source>Comentario</source>
      <translation>Comment</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="240" />
      <source>General</source>
      <translation>General</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="250" />
      <source>Códec</source>
      <translation>Codec</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="252" />
      <source>Resolución</source>
      <translation>Resolution</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="258" />
      <source>Relación de aspecto</source>
      <translation>Aspect Ratio</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="261" />
      <source>Fotogramas por segundo</source>
      <translation>Frames per Second</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="262" />
      <source>Tasa de bits</source>
      <translation>Bit Rate</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="265" />
      <source>Profundidad de color</source>
      <translation>Color Depth</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="272" />
      <source>Vídeo %1</source>
      <translation>Video %1</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="272" />
      <source>Vídeo</source>
      <translation>Video</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="280" />
      <source>Canales</source>
      <translation>Channels</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="280" />
      <source>1 (mono)</source>
      <translation>1 (mono)</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="280" />
      <source>2 (estéreo)</source>
      <translation>2 (stereo)</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="281" />
      <source>Frecuencia de muestreo</source>
      <translation>Sample Rate</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="288" />
      <source>Profundidad</source>
      <translation>Bit Depth</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="289" />
      <source>Idioma</source>
      <translation>Language</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="290" />
      <source>Audio %1</source>
      <translation>Audio %1</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="290" />
      <source>Audio</source>
      <translation>Audio</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="299" />
      <source>Pistas</source>
      <translation>Tracks</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="300" />
      <source>Subtítulos</source>
      <translation>Subtitles</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="330" />
      <source>Cámara</source>
      <translation>Camera</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="331" />
      <source>Objetivo</source>
      <translation>Lens</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="334" />
      <source>Fecha de la foto</source>
      <translation>Date Taken</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="335" />
      <source>Exposición</source>
      <translation>Exposure</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="336" />
      <source>Apertura</source>
      <translation>Aperture</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="338" />
      <source>Distancia focal</source>
      <translation>Focal Length</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="339" />
      <source>Focal equivalente 35 mm</source>
      <translation>35 mm Equivalent Focal Length</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="340" />
      <source>Flash</source>
      <translation>Flash</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="341" />
      <source>Balance de blancos</source>
      <translation>White Balance</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="343" />
      <source>normal</source>
      <translation>normal</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="343" />
      <source>volteada en horizontal</source>
      <translation>flipped horizontally</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="344" />
      <source>girada 180°</source>
      <translation>rotated 180°</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="344" />
      <source>volteada en vertical</source>
      <translation>flipped vertically</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="345" />
      <source>traspuesta</source>
      <translation>transposed</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="345" />
      <source>girada 90° (vertical)</source>
      <translation>rotated 90° (portrait)</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="346" />
      <source>transversa</source>
      <translation>transverse</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="346" />
      <source>girada 270° (vertical)</source>
      <translation>rotated 270° (portrait)</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="348" />
      <source>Orientación</source>
      <translation>Orientation</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="364" />
      <source>Coordenadas</source>
      <translation>Coordinates</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="366" />
      <source>Altitud</source>
      <translation>Altitude</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="369" />
      <source>Toma</source>
      <translation>Shot</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="437" />
      <source>todas del %1</source>
      <translation>all from %1</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="438" />
      <source>del %1 al %2</source>
      <translation>from %1 to %2</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="462" />
      <source>Propiedades de «%1»</source>
      <translation>“%1” Properties</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="463" />
      <source>Propiedades de %1 elementos</source>
      <translation>Properties of %1 Items</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="472" />
      <source>Metadatos</source>
      <translation>Metadata</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="519" />
      <source>&lt;b&gt;%1 elementos&lt;/b&gt;</source>
      <translation>&lt;b&gt;%1 items&lt;/b&gt;</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="527" />
      <source>calculando…</source>
      <translation>calculating…</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="528" />
      <source>Tamaño:</source>
      <translation>Size:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="556" />
      <source>
%1 archivos, %2 carpetas</source>
      <translation>
%1 files, %2 folders</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="566" />
      <source>Ubicación:</source>
      <translation>Location:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="567" />
      <source>Enlace a:</source>
      <translation>Link to:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="568" />
      <source>Ubicación original:</source>
      <translation>Original location:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="569" />
      <source>Creado:</source>
      <translation>Created:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="570" />
      <source>Modificado:</source>
      <translation>Modified:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="571" />
      <source>Último acceso:</source>
      <translation>Last accessed:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="575" />
      <source>Dimensiones:</source>
      <translation>Dimensions:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="575" />
      <source>%1 × %2 píxeles</source>
      <translation>%1 × %2 pixels</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="580" />
      <source>Espacio libre:</source>
      <translation>Free space:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="581" />
      <source>%1 de %2 en %3</source>
      <translation>%1 of %2 on %3</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="596" />
      <source>Propietario:</source>
      <translation>Owner:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="611" />
      <source>Grupo:</source>
      <translation>Group:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="617" />
      <source>&lt;b&gt;Lectura&lt;/b&gt;</source>
      <translation>&lt;b&gt;Read&lt;/b&gt;</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="618" />
      <source>&lt;b&gt;Escritura&lt;/b&gt;</source>
      <translation>&lt;b&gt;Write&lt;/b&gt;</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="619" />
      <source>&lt;b&gt;Acceso&lt;/b&gt;</source>
      <translation>&lt;b&gt;Access&lt;/b&gt;</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="619" />
      <source>&lt;b&gt;Ejecución&lt;/b&gt;</source>
      <translation>&lt;b&gt;Execute&lt;/b&gt;</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="620" />
      <source>Grupo</source>
      <translation>Group</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="638" />
      <source>Permitir ejecutar el archivo como un programa</source>
      <translation>Allow executing the file as a program</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="650" />
      <source>Especiales</source>
      <translation>Special</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="651" />
      <source>Establecer UID (setuid)</source>
      <translation>Set UID (setuid)</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="652" />
      <source>Establecer GID (setgid)</source>
      <translation>Set GID (setgid)</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="653" />
      <source>Bit pegajoso (sticky): solo el dueño puede borrar</source>
      <translation>Sticky bit: only the owner can delete</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="662" />
      <source>Valor octal:</source>
      <translation>Octal value:</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="680" />
      <source>Aplicar también a todo lo que contiene
(a los archivos no se les añade ejecución)</source>
      <translation>Also apply to everything inside
(files don't get execute permission)</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="685" />
      <source>Solo el propietario puede cambiar los permisos.</source>
      <translation>Only the owner can change the permissions.</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="737" />
      <source>Leyendo metadatos…</source>
      <translation>Reading metadata…</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="756" />
      <source>Este archivo no tiene metadatos legibles.</source>
      <translation>This file has no readable metadata.</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="779" />
      <source>Aplicación predeterminada para «%1» (%2):</source>
      <translation>Default application for “%1” (%2):</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="786" />
      <source>  ✓ predeterminada</source>
      <translation>  ✓ default</translation>
    </message>
    <message>
      <location filename="../src/properties.cpp" line="794" />
      <source>Establecer como predeterminada</source>
      <translation>Set as Default</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="180" />
      <source>Conectar</source>
      <translation>Connect</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="180" />
      <source>La dirección «%1» no es válida.</source>
      <translation>The address “%1” isn't valid.</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="186" />
      <source>No se pudo poner en marcha gvfsd-fuse, el puente de GVFS que Luna usa para abrir carpetas remotas en %1.</source>
      <translation>Couldn't start gvfsd-fuse, the GVFS bridge Luna uses to open remote folders in %1.</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="216" />
      <source>Usuario para %1:</source>
      <translation>User for %1:</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="222" />
      <source>Dominio (grupo de trabajo):</source>
      <translation>Domain (workgroup):</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="233" />
      <source>Contraseña de %1:</source>
      <translation>Password for %1:</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="250" />
      <source>El servidor hace una pregunta:</source>
      <translation>The server asks a question:</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="254" />
      <source>Conectar de todos modos</source>
      <translation>Connect Anyway</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="270" />
      <source>No se pudo conectar.</source>
      <translation>Couldn't connect.</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="271" />
      <source>No se pudo conectar con %1:
%2</source>
      <translation>Couldn't connect to %1:
%2</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="280" />
      <source>Se ha conectado con %1, pero su carpeta no aparece en %2.</source>
      <translation>Connected to %1, but its folder doesn't appear in %2.</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="294" />
      <source>Desconectar</source>
      <translation>Disconnect</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="294" />
      <source>No se pudo desconectar:
</source>
      <translation>Couldn't disconnect:
</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="303" />
      <source>Conectar con un servidor</source>
      <translation>Connect to Server</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="310" />
      <source>FTPS (FTP con TLS)</source>
      <translation>FTPS (FTP with TLS)</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="311" />
      <source>Carpeta compartida de Windows (SMB)</source>
      <translation>Windows shared folder (SMB)</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="313" />
      <source>Tipo:</source>
      <translation>Type:</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="315" />
      <source>servidor.ejemplo.com o 192.168.1.10</source>
      <translation>server.example.com or 192.168.1.10</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="316" />
      <source>Servidor:</source>
      <translation>Server:</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="319" />
      <source>predeterminado</source>
      <translation>default</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="320" />
      <source>Puerto:</source>
      <translation>Port:</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="322" />
      <source>nombre del recurso compartido</source>
      <translation>share name</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="323" />
      <source>Recurso:</source>
      <translation>Share:</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="326" />
      <source>Usuario:</source>
      <translation>User:</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="327" />
      <source>Acceso anónimo</source>
      <translation>Anonymous access</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="330" />
      <source>/ (opcional)</source>
      <translation>/ (optional)</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="333" />
      <source>La contraseña se pide al conectar. También puedes escribir la dirección directamente en la barra de ruta: sftp://usuario@servidor/carpeta</source>
      <translation>The password is asked for when connecting. You can also type the address straight into the path bar: sftp://user@server/folder</translation>
    </message>
    <message>
      <location filename="../src/remote.cpp" line="338" />
      <source>&lt;b&gt;Recientes&lt;/b&gt;</source>
      <translation>&lt;b&gt;Recent&lt;/b&gt;</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="105" />
      <source>El nombre queda vacío.</source>
      <translation>The name ends up empty.</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="107" />
      <source>Ese nombre no se puede usar.</source>
      <translation>That name cannot be used.</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="108" />
      <source>Dos elementos acabarían con el mismo nombre.</source>
      <translation>Two items would end up with the same name.</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="149" />
      <source>Renombrar %1 elementos</source>
      <translation>Rename %1 items</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="154" />
      <source>Buscar y reemplazar</source>
      <translation>Find and replace</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="154" />
      <source>Plantilla y numeración</source>
      <translation>Template and numbering</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="154" />
      <source>Añadir texto</source>
      <translation>Add text</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="154" />
      <source>Mayúsculas y minúsculas</source>
      <translation>Upper and lower case</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="155" />
      <source>Cambiar:</source>
      <translation>Change:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="169" />
      <source>Expresión regular (\1… en el reemplazo)</source>
      <translation>Regular expression (\1… in the replacement)</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="170" />
      <source>Distinguir mayúsculas</source>
      <translation>Match case</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="171" />
      <source>Buscar:</source>
      <translation>Find:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="172" />
      <source>Reemplazar por:</source>
      <translation>Replace with:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="177" />
      <source>Foto {n}</source>
      <translation>Photo {n}</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="183" />
      <source>Los necesarios</source>
      <translation>As many as needed</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="186" />
      <source>{nombre}: el nombre actual · {n}: el número · {fecha}: la fecha de modificación (AAAA-MM-DD)</source>
      <translation>{nombre}: the current name · {n}: the number · {fecha}: the modification date (YYYY-MM-DD)</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="189" />
      <source>Plantilla:</source>
      <translation>Template:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="191" />
      <source>Empezar en:</source>
      <translation>Start at:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="192" />
      <source>Cifras:</source>
      <translation>Digits:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="193" />
      <source>Numerar por:</source>
      <translation>Number by:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="198" />
      <source>Al principio:</source>
      <translation>At the start:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="199" />
      <source>Al final:</source>
      <translation>At the end:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="203" />
      <source>todo en minúsculas</source>
      <translation>all lower case</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="203" />
      <source>TODO EN MAYÚSCULAS</source>
      <translation>ALL UPPER CASE</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="203" />
      <source>Cada Palabra Con Mayúscula</source>
      <translation>Each Word Capitalised</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="203" />
      <source>Como una frase</source>
      <translation>Like a sentence</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="204" />
      <source>Poner:</source>
      <translation>Make it:</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="207" />
      <source>No tocar la extensión</source>
      <translation>Keep the extension</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="212" />
      <source>Nombre actual</source>
      <translation>Current name</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="212" />
      <source>Nombre nuevo</source>
      <translation>New name</translation>
    </message>
    <message>
      <location filename="../src/renamedialog.cpp" line="312" />
      <source>Hay nombres que no se pueden usar (en rojo)</source>
      <translation>Some names cannot be used (in red)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="107" />
      <source>Barra de ruta</source>
      <translation>Path Bar</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="107" />
      <source>Luna (menú)</source>
      <translation>Luna (menu)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="121" />
      <source>────  nuevo grupo  ────</source>
      <translation>────  new group  ────</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="126" />
      <source>Lo que hay debajo va en otro grupo</source>
      <translation>What's below goes in another group</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="143" />
      <source>Siempre visible; se puede mover</source>
      <translation>Always visible; can be moved</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="192" />
      <source>Bajar</source>
      <translation>Move Down</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="194" />
      <source>Separar grupo</source>
      <translation>Split Group</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="202" />
      <source>Quitar separación</source>
      <translation>Remove Separator</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="209" />
      <source>Restablecer</source>
      <translation>Reset</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="220" />
      <source>Ajustes de Luna</source>
      <translation>Luna Settings</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="242" />
      <source>Se guarda al momento · Esc: cerrar</source>
      <translation>Saved as you go · Esc: close</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="263" />
      <source>Vista predeterminada:</source>
      <translation>Default view:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="264" />
      <source>Tamaño de los iconos:</source>
      <translation>Icon size:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="265" />
      <source>Tamaño en listas:</source>
      <translation>Size in lists:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="265" />
      <source>Muy pequeño</source>
      <translation>Very small</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="265" />
      <source>Pequeño</source>
      <translation>Small</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="265" />
      <source>Mediano</source>
      <translation>Medium</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="265" />
      <source>Grande</source>
      <translation>Large</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="266" />
      <source>Ordenar por:</source>
      <translation>Sort by:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="267" />
      <source>Orden descendente</source>
      <translation>Descending order</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="268" />
      <source>Carpetas antes que archivos</source>
      <translation>Folders before files</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="270" />
      <source>Fechas:</source>
      <translation>Dates:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="270" />
      <source>Relativas (hoy, ayer…)</source>
      <translation>Relative (today, yesterday…)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="270" />
      <source>Fecha y hora</source>
      <translation>Date and time</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="272" />
      <source>Decimales (kB, MB, GB)</source>
      <translation>Decimal (kB, MB, GB)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="272" />
      <source>Binarias (KiB, MiB, GiB)</source>
      <translation>Binary (KiB, MiB, GiB)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="278" />
      <source>Unidades de tamaño:</source>
      <translation>Size units:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="279" />
      <source>Mostrar cuántos elementos tiene cada carpeta</source>
      <translation>Show how many items each folder has</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="280" />
      <source>Agrupar la vista de iconos:</source>
      <translation>Group the icon view:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="280" />
      <source>Por tipo</source>
      <translation>By type</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="280" />
      <source>Por fecha de modificación</source>
      <translation>By modification date</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="283" />
      <source>Apariencia</source>
      <translation>Appearance</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="285" />
      <source>Del sistema (%1)</source>
      <translation>System (%1)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="291" />
      <source>El idioma cambia al reiniciar Luna.</source>
      <translation>The language changes when Luna restarts.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="292" />
      <source>Reiniciar ahora</source>
      <translation>Restart Now</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="294" />
      <source>Idioma:</source>
      <translation>Language:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="308" />
      <source>Iconos del tema GTK</source>
      <translation>GTK theme icons</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="308" />
      <source>Glifos de Omarchy (Nerd Font, colores del tema)</source>
      <translation>Omarchy glyphs (Nerd Font, theme colors)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="308" />
      <source>Líneas, como Files de Omarchy</source>
      <translation>Lines, like Omarchy’s Files</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="314" />
      <source>Estilo de iconos:</source>
      <translation>Icon style:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="317" />
      <source>la de Qt</source>
      <translation>Qt’s</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="320" />
      <source>La de Omarchy, como Files (%1)</source>
      <translation>Omarchy’s, like Files (%1)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="326" />
      <source>Tipografía:</source>
      <translation>Font:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="328" />
      <source>Seguir al sistema (%1)</source>
      <translation>Follow the system (%1)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="330" />
      <source>%1 (incluido en Luna)</source>
      <translation>%1 (bundled with Luna)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="336" />
      <source>Tema de iconos GTK:</source>
      <translation>GTK icon theme:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="341" />
      <source>Usar el del tema</source>
      <translation>Use the theme's</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="344" />
      <source>Del tema (%1)</source>
      <translation>From the theme (%1)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="352" />
      <source>Color de acento</source>
      <translation>Accent Color</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="365" />
      <source>Color de acento:</source>
      <translation>Accent color:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="366" />
      <source>Texto de las vistas:</source>
      <translation>View text:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="366" />
      <source>Como el sistema</source>
      <translation>Like the system</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="376" />
      <source>cuadradas</source>
      <translation>square</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="385" />
      <source>Redondez de las esquinas:</source>
      <translation>Corner roundness:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="387" />
      <source>Juntos, con una línea fina</source>
      <translation>Together, with a thin line</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="387" />
      <source>Separados, como en Sonata</source>
      <translation>Apart, as in Sonata</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="393" />
      <source>Separación entre módulos:</source>
      <translation>Spacing between modules:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="394" />
      <source>«Seguir al sistema» usa el tema que pone Omarchy al cambiar de tema (gsettings). Los demás colores de la ventana salen del tema activo de Omarchy.</source>
      <translation>“Follow the system” uses the theme Omarchy sets when you change themes (gsettings). The other window colors come from the active Omarchy theme.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="399" />
      <source>Estilo:</source>
      <translation>Style:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="399" />
      <source>Iconos juntos (agrupados)</source>
      <translation>Grouped icons</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="402" />
      <source>De arriba abajo = de izquierda a derecha. Arrastra para mover, marca para mostrar y usa las separaciones para formar grupos (con el estilo «Iconos juntos» cada grupo va unido). Clic derecho sobre la barra para cambios rápidos.</source>
      <translation>Top to bottom = left to right. Drag to move, tick to show and use separators to form groups (with the “Grouped icons” style each group is joined). Right-click the bar for quick changes.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="409" />
      <source>Izquierda</source>
      <translation>Left</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="409" />
      <source>Derecha</source>
      <translation>Right</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="415" />
      <source>Posición:</source>
      <translation>Position:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="416" />
      <source>Mostrar la barra lateral (F9)</source>
      <translation>Show the sidebar (F9)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="417" />
      <source>Ocultarla cuando la ventana es estrecha (menos de 720 px, como media pantalla)</source>
      <translation>Hide it when the window is narrow (under 720 px, like half the screen)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="418" />
      <source>Aunque se oculte, F9 o el botón de abajo a la izquierda la muestran mientras la ventana siga estrecha.</source>
      <translation>Even when hidden, F9 or the button at the bottom left shows it while the window stays narrow.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="419" />
      <source>Tamaño del texto:</source>
      <translation>Text size:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="419" />
      <source>Automático (algo menor)</source>
      <translation>Automatic (a bit smaller)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="429" />
      <source>Espaciado:</source>
      <translation>Spacing:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="429" />
      <source>Compacto</source>
      <translation>Compact</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="429" />
      <source>Normal</source>
      <translation>Normal</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="429" />
      <source>Amplio</source>
      <translation>Roomy</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="430" />
      <source>Lugares</source>
      <translation>Places</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="431" />
      <source>Marcadores</source>
      <translation>Bookmarks</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="432" />
      <source>Dispositivos</source>
      <translation>Devices</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="433" />
      <source>Los marcadores son los de GTK (~/.config/gtk-3.0/bookmarks): los mismos que ve Nautilus y la barra. Arrastra carpetas a la barra para añadirlas y arrástralos para reordenarlos.</source>
      <translation>Bookmarks are GTK's (~/.config/gtk-3.0/bookmarks): the same ones Nautilus and the bar show. Drag folders onto the sidebar to add them and drag them to reorder.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="437" />
      <source>Comportamiento</source>
      <translation>Behavior</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="438" />
      <source>Abrir con un solo clic</source>
      <translation>Open with a single click</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="439" />
      <source>Clic central abre carpetas en pestaña nueva</source>
      <translation>Middle click opens folders in a new tab</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="440" />
      <source>Desplazamiento suave con la rueda del ratón</source>
      <translation>Smooth mouse wheel scrolling</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="441" />
      <source>Velocidad de la rueda:</source>
      <translation>Wheel speed:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="442" />
      <source>Velocidad del touchpad:</source>
      <translation>Touchpad speed:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="443" />
      <source>Escribir filtra la carpeta (si no, salta al nombre)</source>
      <translation>Typing filters the folder (otherwise jumps to the name)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="444" />
      <source>Al buscar, incluir subcarpetas por defecto</source>
      <translation>When searching, include subfolders by default</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="445" />
      <source>Preguntar antes de mover a la papelera</source>
      <translation>Ask before moving to the trash</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="446" />
      <source>Preguntar antes de eliminar definitivamente</source>
      <translation>Ask before deleting permanently</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="449" />
      <source>Nunca</source>
      <translation>Never</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="449" />
      <source>Lo que lleve más de %1 días</source>
      <translation>Whatever has been there more than %1 days</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="459" />
      <source>Vaciar la papelera sola:</source>
      <translation>Empty the trash by itself:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="460" />
      <source>Recordar las pestañas al cerrar</source>
      <translation>Remember tabs on close</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="462" />
      <source>En la vista previa de una canción, escuchar 30 segundos de la mitad</source>
      <translation>In a song's preview, play 30 seconds from its middle</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="463" />
      <source>Programas y scripts:</source>
      <translation>Programs and scripts:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="463" />
      <source>Preguntar qué hacer</source>
      <translation>Ask what to do</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="463" />
      <source>Abrirlos como texto</source>
      <translation>Open them as text</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="463" />
      <source>Ejecutarlos</source>
      <translation>Run them</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="464" />
      <source>Acciones propias: los programas ejecutables de ~/.config/luna/acciones salen en el menú contextual (Acciones) y reciben los archivos seleccionados. El ejemplo de esa carpeta explica cómo limitarlas a ciertos tipos.</source>
      <translation>Your own actions: the executable programs in ~/.config/luna/acciones show in the context menu (Actions) and get the selected files. The example in that folder explains how to limit them to some types.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="467" />
      <source>Usar Luna para abrir y guardar archivos en las demás apps</source>
      <translation>Use Luna to open and save files in other apps</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="474" />
      <source>Selector de archivos</source>
      <translation>File chooser</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="480" />
      <source>Los diálogos «Abrir» y «Guardar» de las apps que usan el portal del escritorio (Firefox, Chromium, las de GTK y Qt…) pasan a ser Luna. La primera vez pide la contraseña para copiar un archivo en /usr/share/xdg-desktop-portal; cambia la línea del selector en %1 y reinicia el portal. Al quitarlo vuelve el selector de antes.</source>
      <translation>The “Open” and “Save” dialogs of the apps that use the desktop portal (Firefox, Chromium, GTK and Qt apps…) become Luna. The first time it asks for the password to copy a file into /usr/share/xdg-desktop-portal; it changes the chooser line in %1 and restarts the portal. Turning it off brings back the chooser you had.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="487" />
      <source>Miniaturas</source>
      <translation>Thumbnails</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="488" />
      <source>Mostrar miniaturas</source>
      <translation>Show thumbnails</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="489" />
      <source>De vídeos y carátulas de música (ffmpegthumbnailer)</source>
      <translation>For videos and music covers (ffmpegthumbnailer)</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="490" />
      <source>De documentos PDF</source>
      <translation>For PDF documents</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="491" />
      <source>De libros (EPUB), cómics (CBZ, CBR) y tipos de letra</source>
      <translation>From books (EPUB), comics (CBZ, CBR) and fonts</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="500" />
      <source>Tamaño máximo de imagen:</source>
      <translation>Maximum image size:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="501" />
      <source>Las miniaturas se guardan en ~/.cache/thumbnails (compartidas con Nautilus) y se generan con dos hilos como máximo para no cargar la CPU.</source>
      <translation>Thumbnails are stored in ~/.cache/thumbnails (shared with Nautilus) and made with at most two threads so the CPU isn't loaded.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="511" />
      <source>Orden:</source>
      <translation>Command:</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="512" />
      <source>Terminal aparte, en la carpeta actual (Mayús+F4). Por defecto xdg-terminal-exec, la terminal de Omarchy.</source>
      <translation>Separate terminal, in the current folder (Shift+F4). Default is xdg-terminal-exec, Omarchy's terminal.</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="513" />
      <source>Con el terminal integrado abierto (F4), un clic en un archivo escribe su nombre</source>
      <translation>With the docked terminal open (F4), clicking a file types its name</translation>
    </message>
    <message>
      <location filename="../src/settingsdialog.cpp" line="514" />
      <source>Solo mientras el terminal espera órdenes. Arrastrar archivos al terminal escribe sus rutas completas.</source>
      <translation>Only while the terminal waits for commands. Dragging files onto the terminal types their full paths.</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="134" />
      <source>No se pudo montar %1</source>
      <translation>Couldn't mount %1</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="310" />
      <source>Etiquetas</source>
      <translation>Labels</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="317" />
      <source>Red</source>
      <translation>Network</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="324" />
      <source>Conectar a un servidor</source>
      <translation>Connect to Server</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="346" />
      <source>Luna Android en %1 (SFTP)</source>
      <translation>Luna Android on %1 (SFTP)</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="370" />
      <source>%1 libres de %2</source>
      <translation>%1 free of %2</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="372" />
      <source>Sistema de archivos</source>
      <translation>File System</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="403" />
      <source>Volumen de %1 GB</source>
      <translation>%1 GB Volume</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="404" />
      <source>%1 · sin montar (clic para montar)</source>
      <translation>%1 · not mounted (click to mount)</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="441" />
      <source>No se pudo expulsar %1</source>
      <translation>Couldn't eject %1</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="499" />
      <source>Renombrar marcador…</source>
      <translation>Rename Bookmark…</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="501" />
      <source>Renombrar marcador</source>
      <translation>Rename Bookmark</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="509" />
      <source>Quitar marcador</source>
      <translation>Remove Bookmark</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="524" />
      <source>Expulsar</source>
      <translation>Eject</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="532" />
      <source>Mostrar lugares</source>
      <translation>Show Places</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="537" />
      <source>Mostrar marcadores</source>
      <translation>Show Bookmarks</translation>
    </message>
    <message>
      <location filename="../src/sidebar.cpp" line="543" />
      <source>Mostrar dispositivos</source>
      <translation>Show Devices</translation>
    </message>
    <message>
      <location filename="../src/tags.cpp" line="36" />
      <source>Rojo</source>
      <translation>Red</translation>
    </message>
    <message>
      <location filename="../src/tags.cpp" line="36" />
      <source>Naranja</source>
      <translation>Orange</translation>
    </message>
    <message>
      <location filename="../src/tags.cpp" line="36" />
      <source>Amarillo</source>
      <translation>Yellow</translation>
    </message>
    <message>
      <location filename="../src/tags.cpp" line="36" />
      <source>Verde</source>
      <translation>Green</translation>
    </message>
    <message>
      <location filename="../src/tags.cpp" line="37" />
      <source>Azul</source>
      <translation>Blue</translation>
    </message>
    <message>
      <location filename="../src/tags.cpp" line="37" />
      <source>Morado</source>
      <translation>Purple</translation>
    </message>
    <message>
      <location filename="../src/tags.cpp" line="37" />
      <source>Gris</source>
      <translation>Grey</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="82" />
      <source>copiar %1</source>
      <translation>copy %1</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="83" />
      <source>mover %1</source>
      <translation>move %1</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="84" />
      <source>crear enlace a %1</source>
      <translation>create link to %1</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="85" />
      <source>mover a la papelera %1</source>
      <translation>move %1 to the trash</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="86" />
      <source>restaurar %1</source>
      <translation>restore %1</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="87" />
      <source>renombrar %1</source>
      <translation>rename %1</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="88" />
      <source>crear %1</source>
      <translation>create %1</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="93" />
      <source>Deshacer </source>
      <translation>Undo </translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="94" />
      <source>Rehacer </source>
      <translation>Redo </translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="141" />
      <source>No se pudo quitar el enlace «%1»: %2</source>
      <translation>Couldn't remove the link “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="143" />
      <source>No se pudo crear el enlace «%1»: %2</source>
      <translation>Couldn't create the link “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="167" />
      <source>No se pudo renombrar «%1»: %2</source>
      <translation>Couldn't rename “%1”: %2</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="170" />
      <source>No se pudo deshacer: </source>
      <translation>Couldn't undo: </translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="170" />
      <source>No se pudo rehacer: </source>
      <translation>Couldn't redo: </translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="178" />
      <source>No se pudo renombrar «%1».</source>
      <translation>Couldn't rename “%1”.</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="193" />
      <source>No se pudo crear «%1».</source>
      <translation>Couldn't create “%1”.</translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="209" />
      <source>Deshecho: </source>
      <translation>Undone: </translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="209" />
      <source>Rehecho: </source>
      <translation>Redone: </translation>
    </message>
    <message>
      <location filename="../src/undo.cpp" line="210" />
      <source> (con errores: %1)</source>
      <translation> (with errors: %1)</translation>
    </message>
    <message>
      <source>Nuevo nombre (# = número, se conserva la extensión):</source>
      <translation type="vanished">New name (# = number, the extension is kept):</translation>
    </message>
    <message>
      <source>Archivo #</source>
      <translation type="vanished">File #</translation>
    </message>
    <message>
      <source>Menú</source>
      <translation type="vanished">Menu</translation>
    </message>
    <message>
      <source>C++ y Qt 6 · metadatos con libmediainfo y exiv2 · miniaturas con ffmpegthumbnailer y poppler</source>
      <translation type="vanished">C++ and Qt 6 · metadata with libmediainfo and exiv2 · thumbnails with ffmpegthumbnailer and poppler</translation>
    </message>
    <message>
      <source> (variable)</source>
      <translation type="vanished"> (variable)</translation>
    </message>
    <message>
      <source> (constante)</source>
      <translation type="vanished"> (constant)</translation>
    </message>
    <message>
      <source>Espacio de color</source>
      <translation type="vanished">Color Space</translation>
    </message>
    <message>
      <source>Compresión</source>
      <translation type="vanished">Compression</translation>
    </message>
    <message>
      <source>1 elemento

</source>
      <translation type="vanished">1 item

</translation>
    </message>
    <message>
      <source>%1 elementos

</source>
      <translation type="vanished">%1 items

</translation>
    </message>
    <message>
      <source>… y %1 más</source>
      <translation type="vanished">… and %1 more</translation>
    </message>
  </context>
</TS>

//! The English of the tools (archives, GnuPG, git, images, comparing, own
//! actions), kept apart from the table in `i18n.rs` so that the two can
//! grow without stepping on each other. [`crate::i18n::tr`] looks in both.

/// Puts `values` where `text` says `%1`, `%2`… (up to `%9`), as the
/// translations of Luna 1.5.1 are written. A value is never read again for
/// marks: a file called `%2` stays `%2`.
pub(crate) fn fill(text: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(text.len() + values.iter().map(|v| v.len()).sum::<usize>());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let digit = chars.peek().and_then(|d| d.to_digit(10)).filter(|d| c == '%' && (1..=9).contains(d));
        match digit.and_then(|d| values.get(d as usize - 1)) {
            Some(value) => {
                out.push_str(value);
                chars.next();
            }
            None => out.push(c),
        }
    }
    out
}

pub(crate) const EN: &[(&str, &str)] = &[
    // Shared.
    ("Falta el programa «%1».", "The program “%1” is not installed."),
    ("archivo", "archive"),
    // Archives.
    ("No es un comprimido que Luna sepa leer.", "It is not an archive Luna can read."),
    ("Está cifrado: hace falta la contraseña.", "It is encrypted: the password is needed."),
    ("No está en el comprimido.", "It is not in the archive."),
    ("Extrayendo «%1»…", "Extracting “%1”…"),
    ("Abierto «%1» (copia temporal)", "Opened “%1” (temporary copy)"),
    ("No se pudo extraer: %1", "Could not extract: %1"),
    ("no hay sitio para la copia temporal", "there is nowhere to put the temporary copy"),
    ("Comprimido cifrado: hace falta la contraseña para ver su contenido", "Encrypted archive: the password is needed to see what it holds"),
    ("No se puede leer el contenido.", "Its content cannot be read."),
    ("1 archivo", "1 file"),
    ("%1 archivos", "%1 files"),
    ("1 carpeta", "1 folder"),
    ("%1 carpetas", "%1 folders"),
    ("%1 sin comprimir", "%1 uncompressed"),
    ("solo los primeros %1", "only the first %1"),
    ("🔒 con contraseña", "🔒 with a password"),
    ("Doble clic abre un archivo sin extraer el resto", "Double click opens a file without extracting the rest"),
    ("Formato de «%1»:", "Format of “%1”:"),
    ("Comprimiendo…", "Compressing…"),
    ("Creado «%1»", "Created “%1”"),
    ("Error al comprimir", "Error compressing"),
    ("Extrayendo…", "Extracting…"),
    ("Extraído en «%1»", "Extracted into “%1”"),
    ("Error al extraer", "Error extracting"),
    ("No se extrae «%1»:", "“%1” is not extracted:"),
    ("su ruta es absoluta.", "its path is absolute."),
    ("su ruta sale de la carpeta con «..».", "its path leaves the folder with “..”."),
    ("su nombre no se puede usar en este sistema.", "its name cannot be used on this system."),
    ("su ruta pasa por un enlace.", "its path goes through a link."),
    ("es un enlace que apunta fuera de la carpeta.", "it is a link that points outside the folder."),
    ("hay un archivo donde iba una carpeta.", "there is a file where a folder was to go."),
    ("hay una carpeta donde iba un archivo.", "there is a folder where a file was to go."),
    ("no es un archivo ni una carpeta.", "it is neither a file nor a folder."),
    // GnuPG.
    ("Cifrar «%1»", "Encrypt “%1”"),
    ("Cifrar %1 elementos", "Encrypt %1 items"),
    ("Las contraseñas no coinciden o están vacías.", "The passwords do not match or are empty."),
    ("Marca al menos una persona.", "Tick at least one person."),
    ("Cifrado en «%1»", "Encrypted into “%1”"),
    ("No se pudo cifrar: %1", "Could not encrypt: %1"),
    ("Contraseña de «%1»:", "Password of “%1”:"),
    ("Descifrado en «%1»", "Decrypted into “%1”"),
    ("No se pudo descifrar: %1", "Could not decrypt: %1"),
    ("Firma válida de %1", "Valid signature of %1"),
    ("⚠ ¡La firma NO es válida: el archivo se ha modificado!", "⚠ The signature is NOT valid: the file has been modified!"),
    ("Firmado con una clave que no tienes", "Signed with a key you do not have"),
    ("La contraseña no es correcta.", "The password is not right."),
    ("No tienes la clave privada con la que se cifró.", "You do not have the private key it was encrypted for."),
    ("No es un archivo cifrado con GPG.", "It is not a file encrypted with GPG."),
    ("tú", "you"),
    ("sin verificar", "not verified"),
    ("Aún no hay claves: crea la tuya o importa la de quien vaya a abrirlo.", "There are no keys yet: make yours or import the one of whoever is to open it."),
    ("Creado el par de claves de %1", "Made the pair of keys of %1"),
    ("No se pudo crear la clave: %1", "Could not make the key: %1"),
    ("Claves importadas: %1", "Keys imported: %1"),
    ("No se pudo importar: %1", "Could not import: %1"),
    // git.
    ("sin rama", "no branch"),
    ("sin cambios", "no changes"),
    ("1 cambio", "1 change"),
    ("%1 cambios", "%1 changes"),
    (
        "¿Confías en el repositorio «%1»?\n\nPara hacer esto git ejecuta los programas que el repositorio diga (ganchos, filtros, órdenes de conexión). Si lo has creado o clonado tú, es lo normal; si viene de un comprimido o de un disco ajeno, mejor no.",
        "Do you trust the repository “%1”?\n\nTo do this git runs the programs the repository names (hooks, filters, commands to connect). If you made or cloned it yourself, that is as it should be; if it comes from an archive or from somebody else's disk, better not.",
    ),
    ("Ver cambios", "View changes"),
    ("Añadir al índice (git add)", "Add to the index (git add)"),
    ("Quitar del índice", "Remove from the index"),
    ("Descartar cambios (restaurar)…", "Discard changes (restore)…"),
    ("Resolver con mi versión", "Resolve with my version"),
    ("Resolver con la versión de ellos", "Resolve with their version"),
    ("Historial…", "History…"),
    ("Quién cambió cada línea (blame)", "Who changed each line (blame)"),
    ("Ignorar (añadir a .gitignore)", "Ignore (add to .gitignore)"),
    ("Dejar de seguir (sin borrarlo)", "Stop tracking (without deleting it)"),
    ("Confirmar cambios (commit)…", "Commit changes…"),
    ("Traer cambios (pull)", "Pull changes"),
    ("Enviar cambios (push)", "Push changes"),
    ("Actualizar remotos (fetch)", "Update remotes (fetch)"),
    ("Rama", "Branch"),
    ("Rama: %1", "Branch: %1"),
    ("Guardar cambios aparte (stash)", "Put changes aside (stash)"),
    ("Recuperar lo guardado (stash pop)", "Take back what was put aside (stash pop)"),
    ("Historial del repositorio…", "History of the repository…"),
    ("Abrir lazygit", "Open lazygit"),
    ("Cambios en %1", "Changes in %1"),
    ("Autoría de «%1»", "Authorship of “%1”"),
    ("No hay cambios.", "There are no changes."),
    ("Añadido al índice: %1", "Added to the index: %1"),
    ("Quitado del índice: %1", "Removed from the index: %1"),
    ("¿Volver %1 a la última versión confirmada? Los cambios sin confirmar se pierden.", "Take %1 back to the last committed version? Changes not committed are lost."),
    ("Lo que es nuevo y nunca se confirmó no se borra: solo sale del índice.", "What is new and was never committed is not deleted: it only leaves the index."),
    ("Descartar cambios", "Discard changes"),
    ("Restaurado: %1", "Restored: %1"),
    ("Conflicto resuelto con tu versión", "Conflict resolved with your version"),
    ("Conflicto resuelto con su versión", "Conflict resolved with their version"),
    ("Ya no se sigue: %1", "No longer tracked: %1"),
    ("Añadido a .gitignore: %1", "Added to .gitignore: %1"),
    ("Traídos los cambios", "Changes pulled"),
    ("Cambios enviados", "Changes pushed"),
    ("Rama «%1» enviada", "Branch “%1” pushed"),
    ("Remotos actualizados", "Remotes updated"),
    ("Cambios guardados aparte", "Changes put aside"),
    ("Cambios recuperados", "Changes taken back"),
    ("Ahora en la rama «%1»", "Now on the branch “%1”"),
    ("Creada la rama «%1»", "Made the branch “%1”"),
    ("Nombre de la rama:", "Name of the branch:"),
    ("Repositorio git creado", "git repository made"),
    ("Historial del repositorio", "History of the repository"),
    ("Historial de %1", "History of %1"),
    ("¿Volver «%1» a como estaba en %2 («%3»)? Los cambios sin confirmar del archivo se pierden.", "Take “%1” back to how it was in %2 (“%3”)? The file's changes not committed are lost."),
    ("«%1» restaurado a %2", "“%1” restored to %2"),
    ("nuevo", "new"),
    ("borrado", "deleted"),
    ("renombrado", "renamed"),
    ("No hay nada que confirmar.", "There is nothing to commit."),
    ("Archivos que entran en la confirmación:", "Files that go into the commit:"),
    ("Escribe un mensaje que explique los cambios.", "Write a message that explains the changes."),
    ("Cambios confirmados", "Changes committed"),
    ("git %1 falló", "git %1 failed"),
    // Images.
    ("Girar a la derecha", "Turn right"),
    ("Girar a la izquierda", "Turn left"),
    ("Máximo 3840 px (4K)", "At most 3840 px (4K)"),
    ("Máximo 1920 px", "At most 1920 px"),
    ("Máximo 1280 px", "At most 1280 px"),
    ("La mitad (50 %)", "Half (50 %)"),
    ("Imagen girada", "Image turned"),
    ("%1 imágenes giradas", "%1 images turned"),
    ("Copia reducida creada", "Smaller copy made"),
    ("%1 copias reducidas creadas", "%1 smaller copies made"),
    ("Imagen convertida a %1", "Image converted to %1"),
    ("%1 imágenes convertidas a %2", "%1 images converted to %2"),
    (" (%1 con errores)", " (%1 with errors)"),
    // Comparing.
    ("Comparar «%1» con «%2»", "Compare “%1” with “%2”"),
    ("Solo en «%1»", "Only in “%1”"),
    ("Más nuevo en «%1»", "Newer in “%1”"),
    ("Distintos, misma fecha", "Different, same date"),
    ("Iguales", "The same"),
    ("Tienen la misma fecha y distinto tamaño: decide tú cuál vale.", "They have the same date and another size: you decide which is right."),
    ("Comparando…", "Comparing…"),
    ("Las dos carpetas están vacías.", "Both folders are empty."),
    ("Las dos carpetas tienen lo mismo (%1 archivos).", "Both folders hold the same (%1 files)."),
    (
        "Faltan en «%2»: %3 · faltan en «%1»: %4 · más nuevos en «%1»: %5 · en «%2»: %6 · distintos: %7",
        "Missing in “%2”: %3 · missing in “%1”: %4 · newer in “%1”: %5 · in “%2”: %6 · different: %7",
    ),
    ("← Copiar a «%1»", "← Copy to “%1”"),
    ("Copiar a «%1» →", "Copy to “%1” →"),
    ("Sincronizar los dos", "Make both the same"),
    (
        "Se copia lo marcado que falta en un lado o es más nuevo en el otro; lo más viejo se reemplaza. Nada se borra.",
        "What is ticked and is missing on one side or newer on the other is copied; what is older is replaced. Nothing is deleted.",
    ),
    // Own actions.
    ("Acciones", "Actions"),
    ("Ninguna para esto", "None for this"),
    ("Abrir la carpeta de acciones", "Open the folder of actions"),
    ("código %1", "code %1"),
    ("«%1» falló: %2", "“%1” failed: %2"),
    ("No se pudo abrir el terminal para «%1»", "Could not open the terminal for “%1”"),
    ("No se pudo ejecutar «%1»", "Could not run “%1”"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i18n_fill_puts_each_value_in_its_place() {
        assert_eq!(fill("Creado «%1»", &["a.zip"]), "Creado «a.zip»");
        assert_eq!(fill("%2 antes que %1, y %1 otra vez", &["uno", "dos"]), "dos antes que uno, y uno otra vez");
        // A value is text, not a pattern to fill again.
        assert_eq!(fill("«%1» y «%2»", &["%2", "x"]), "«%2» y «x»");
        // What has no value stays as written; so does a `%` that is just a `%`.
        assert_eq!(fill("La mitad (50 %) de %3", &["a"]), "La mitad (50 %) de %3");
        assert_eq!(fill("100%", &["a"]), "100%");
    }

    #[test]
    fn i18n_every_text_of_the_tools_keeps_its_marks() {
        for (es, en) in EN {
            for n in 1..=9 {
                let mark = format!("%{n}");
                assert_eq!(es.contains(&mark), en.contains(&mark), "{es}");
            }
            assert!(!en.is_empty());
        }
        // No text twice, here or in the main table: the first would win unseen.
        let mut seen = std::collections::HashSet::new();
        for (es, _) in EN {
            assert!(seen.insert(*es), "twice: {es}");
            // Luna's own file may say it its way; otherwise it is this table's.
            let said = crate::i18n::tr(crate::i18n::Lang::En, es);
            let here = EN.iter().find(|(k, _)| k == es).unwrap().1;
            assert!(said == here || crate::i18n::from_luna(es) == Some(said), "{es}");
        }
    }
}

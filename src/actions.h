// Your own actions in the right-click menu: executable scripts in
// ~/.config/luna/acciones, run with the selected paths as arguments and the
// folder as working directory (like Nautilus's scripts). A few comment lines
// near the top tune each one:
//
//   # Nombre: Convertir a MP3          what the menu says (default: the file name)
//   # Tipos: audio/*; video/mp4        which files it is for (MIME types, * as a
//                                      wildcard; "carpeta" for folders; default: any file)
//   # Terminal: sí                     run it in a terminal window, to see its output
#pragma once
#include <QList>
#include <QString>
#include <QStringList>
#include <functional>

namespace Actions {
struct Action {
    QString path, name;
    QStringList types;    // MIME globs, or "carpeta"
    bool terminal = false;
};
QString folder();                 // ~/.config/luna/acciones (created with an example if missing)
QList<Action> all();              // sorted by name
Action parse(const QString &path, const QByteArray &head);   // from the script's first lines
// Whether it applies to items of these MIME types ("inode/directory" for folders).
bool matches(const Action &a, const QStringList &mimes);
// Runs it; `report` gets a line to show in the status bar when it fails.
void run(const Action &a, const QStringList &paths, const QString &cwd, const std::function<void(const QString &)> &report);
}

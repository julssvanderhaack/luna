// Line icons like Files (Folio), Omarchy's own file manager: one stroke on a
// 24×24 grid, no fill. Folio's drawings are reused (MIT licence, © Omacom);
// the ones Luna needs and Folio lacks are drawn in the same manner.
#pragma once
#include <QString>

namespace LineIcons {
// SVG path data in a 24×24 box, or an empty string for an unknown name.
// `rounded`: boxes get 2 px corners, as Folio does when the theme rounds.
QString path(const QString &name, bool rounded);
// Folio's file kinds: folder, pictures, videos, music, documents, code,
// archive, disc, spreadsheet, presentation, font, database, package,
// executable, or file.
QString kindForMime(const QString &mime);
// A whole SVG document for the icon at `px` pixels: the stroke keeps about
// Folio's 1.6 px at toolbar sizes and thickens a little for big tiles.
QByteArray svg(const QString &name, const QString &color, int px, bool rounded);
}

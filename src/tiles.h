// The icon view's items in the "Files" icon style, drawn like the tiles of
// Omarchy's file manager: a flat folder, a rounded tile with the kind's line
// drawing and the extension on a badge, or the file's own picture with
// rounded corners (a play mark on videos, the first lines of a text).
#pragma once
#include <QColor>
#include <QPainterPath>
#include <QRect>
#include <QString>
#include <QStringList>

class QModelIndex;
class QPainter;
class QPixmap;

namespace Tiles {
// The box the art is drawn in for an icon size (Ajustes → zoom): as high as
// the icon of the other styles, a third wider.
QSize artSize(int iconSize);
// The file's extension as its badge says it: upper case, four characters at
// most ("APPI" for .AppImage); empty for a folder or a name without one.
QString badge(const QString &name);
// The palette colour a kind of file (LineIcons::kindForMime) is drawn in.
QColor kindColor(const QString &kind);
// A folder's outline in `r`: a tab at the top left, corners rounded by `radius`.
QPainterPath folderPath(const QRectF &r, qreal radius);
// Where a picture of `natural` size goes in the art box: whole, or filling
// the box (`crop`, a video's frame; the caller clips).
QRectF pictureRect(const QRectF &art, const QSizeF &natural, bool crop);
// Draws the art of the model's item `i` (FsModel roles) in `art`.
void paint(QPainter *p, const QRect &art, const QModelIndex &i, bool selected, bool hover);
// The colour label's dot (Tags), with a rim of the view's background, centred on `at`.
void paintTagDot(QPainter *p, const QPointF &at, qreal diameter, int tag);
}

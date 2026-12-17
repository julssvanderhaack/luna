#include "tiles.h"
#include "fsmodel.h"
#include "lineicons.h"
#include "settings.h"
#include "tags.h"
#include "theme.h"
#include <QModelIndex>
#include <QPainter>
#include <QPixmap>
#include <QPixmapCache>
#include <QSvgRenderer>

namespace {
QColor alpha(QColor c, qreal a)
{
    c.setAlphaF(a);
    return c;
}

// Qt.tint: `over` laid on `base` by its own alpha.
QColor tint(const QColor &base, const QColor &over)
{
    const qreal a = over.alphaF();
    return QColor::fromRgbF(base.redF() * (1 - a) + over.redF() * a, base.greenF() * (1 - a) + over.greenF() * a,
                            base.blueF() * (1 - a) + over.blueF() * a);
}

// A line drawing as a pixmap; the same few are asked for on every repaint.
QPixmap glyph(const QString &name, const QColor &color, int px, qreal dpr)
{
    const bool rounded = Settings::get().cornerRadius > 0;
    const QString key = QString("luna-tile/%1/%2/%3/%4/%5").arg(name, color.name(QColor::HexArgb)).arg(px).arg(qRound(dpr * 100)).arg(rounded);
    QPixmap pm;
    if (QPixmapCache::find(key, &pm)) return pm;
    pm = QPixmap(QSize(px, px) * dpr);
    pm.setDevicePixelRatio(dpr);
    pm.fill(Qt::transparent);
    QPainter p(&pm);
    p.setRenderHint(QPainter::Antialiasing);
    QSvgRenderer svg(LineIcons::svg(name, color.name(QColor::HexRgb), px, rounded));
    svg.render(&p, QRectF(0, 0, px, px));
    p.end();
    QPixmapCache::insert(key, pm);
    return pm;
}

qreal cornerFor(qreal side)
{
    const int r = Settings::get().cornerRadius;
    return r <= 0 ? 0 : std::min<qreal>(r + 2, side * 0.12);
}

// The rounded square behind a file's drawing or a text's lines.
QRectF tileRect(const QRect &art)
{
    const qreal side = std::min<qreal>(art.height() * 0.94, art.width());
    return QRectF(art.center().x() + 0.5 - side / 2, art.y() + (art.height() - side) / 2, side, side);
}

void paintTileBack(QPainter *p, const QRectF &t, bool selected, bool hover)
{
    const Theme &th = Theme::get();
    const qreal r = cornerFor(t.width());
    if (selected) {
        p->setPen(QPen(th.accent, 2));
        p->setBrush(alpha(th.accent, 0.30));
    } else {
        p->setPen(QPen(alpha(th.fg, hover ? 0.16 : 0.09), 1));
        p->setBrush(alpha(th.fg, hover ? 0.11 : 0.06));
    }
    p->drawRoundedRect(t.adjusted(0.5, 0.5, -0.5, -0.5), r, r);
}

// Like Nautilus's emblem-unreadable: a red disc with an X at the lower right.
void paintUnreadable(QPainter *p, const QRectF &around)
{
    const Theme &th = Theme::get();
    const qreal d = std::clamp(around.height() * 0.3, 10.0, 30.0);
    const QRectF disc(around.right() - d * 0.8, around.bottom() - d * 0.8, d, d);
    p->setPen(QPen(th.bg, std::max(1.0, d * 0.09)));
    p->setBrush(th.red);
    p->drawEllipse(disc);
    const qreal in = d * 0.31;
    p->setPen(QPen(th.bg, std::max(1.2, d * 0.14), Qt::SolidLine, Qt::RoundCap));
    p->drawLine(disc.topLeft() + QPointF(in, in), disc.bottomRight() - QPointF(in, in));
    p->drawLine(disc.topRight() + QPointF(-in, in), disc.bottomLeft() + QPointF(in, -in));
}
} // namespace

QSize Tiles::artSize(int iconSize) { return QSize(qRound(iconSize * 4 / 3.0), iconSize); }

QString Tiles::badge(const QString &name)
{
    const int dot = name.lastIndexOf('.');
    if (dot <= 0 || dot == name.size() - 1) return {};   // none, a dot file, or a trailing dot
    const QString ext = name.mid(dot + 1);
    if (ext.size() > 10) return {};   // "1. Introducción" has no extension
    for (const QChar c : ext)
        if (!c.isLetterOrNumber() && c != '+' && c != '-' && c != '_') return {};
    return ext.left(4).toUpper();
}

QColor Tiles::kindColor(const QString &kind)
{
    const Theme &t = Theme::get();
    if (kind == "package" || kind == "disc") return t.yellow;
    if (kind == "archive" || kind == "presentation" || kind == "database") return t.orange;
    if (kind == "spreadsheet") return t.green;
    if (kind == "documents") return t.blue;
    if (kind == "code") return t.cyan;
    if (kind == "pictures" || kind == "music") return t.magenta;
    if (kind == "videos" || kind == "executable") return t.red;
    return t.fgDim;
}

QPainterPath Tiles::folderPath(const QRectF &r, qreal radius)
{
    const qreal w = r.width(), h = r.height();
    const qreal tabH = h * 0.075, tabW = w * 0.34, slope = tabH * 1.1;
    const qreal rad = std::min({radius, tabH, w / 6});
    const qreal x1 = r.left(), x2 = r.right(), y1 = r.top(), y2 = r.bottom(), yb = y1 + tabH;   // yb: where the body starts
    QPainterPath path;
    if (rad <= 0) {
        path.moveTo(x1, y1);
        path.lineTo(x1 + tabW, y1);
        path.lineTo(x1 + tabW + slope, yb);
        path.lineTo(x2, yb);
        path.lineTo(x2, y2);
        path.lineTo(x1, y2);
        path.closeSubpath();
        return path;
    }
    path.moveTo(x1, y1 + rad);
    path.quadTo(x1, y1, x1 + rad, y1);
    path.lineTo(x1 + tabW - rad, y1);
    path.quadTo(x1 + tabW, y1, x1 + tabW + slope * 0.5, y1 + tabH * 0.5);   // the tab bends down into the body
    path.quadTo(x1 + tabW + slope, yb, x1 + tabW + slope + rad, yb);
    path.lineTo(x2 - rad, yb);
    path.quadTo(x2, yb, x2, yb + rad);
    path.lineTo(x2, y2 - rad);
    path.quadTo(x2, y2, x2 - rad, y2);
    path.lineTo(x1 + rad, y2);
    path.quadTo(x1, y2, x1, y2 - rad);
    path.closeSubpath();
    return path;
}

QRectF Tiles::pictureRect(const QRectF &art, const QSizeF &natural, bool crop)
{
    if (natural.isEmpty()) return art;
    const QSizeF s = natural.scaled(art.size(), crop ? Qt::KeepAspectRatioByExpanding : Qt::KeepAspectRatio);
    return QRectF(art.center().x() - s.width() / 2, art.center().y() - s.height() / 2, s.width(), s.height());
}

void Tiles::paint(QPainter *p, const QRect &art, const QModelIndex &i, bool selected, bool hover)
{
    const Theme &th = Theme::get();
    const qreal dpr = p->device()->devicePixelRatioF();
    p->save();
    p->setRenderHint(QPainter::Antialiasing);
    p->setRenderHint(QPainter::SmoothPixmapTransform);
    if (i.data(FsModel::HiddenRole).toBool()) p->setOpacity(p->opacity() * 0.55);
    const bool unreadable = i.data(FsModel::UnreadableRole).toBool();
    QRectF drawn;   // what the art covers, for the emblem

    if (i.data(FsModel::IsDirRole).toBool()) {
        // as wide as the box, in a folder's proportions
        const qreal w = std::min<qreal>(art.width(), art.height() / 0.74), h = w * 0.74;
        drawn = QRectF(art.center().x() + 0.5 - w / 2, art.y() + (art.height() - h) / 2, w, h).adjusted(1, 1, -1, -1);
        const QPainterPath path = folderPath(drawn, Settings::get().cornerRadius <= 0 ? 0 : std::min<qreal>(Settings::get().cornerRadius + 2, w * 0.06));
        // Files' card: the theme's folder fill, tinted by the accent when
        // selected and by a breath of the text under the pointer.
        if (selected) {
            p->setPen(QPen(th.accent, 1.5));
            p->setBrush(tint(th.folderFill, alpha(th.accent, 0.3)));
        } else {
            p->setPen(Qt::NoPen);
            p->setBrush(hover ? tint(th.folderFill, alpha(th.fg, 0.06)) : th.folderFill);
        }
        p->drawPath(path);
    } else if (const QPixmap px = i.data(FsModel::ThumbRole).value<QPixmap>(); !px.isNull()) {
        const QString mime = i.data(FsModel::MimeRole).toString();
        const bool video = mime.startsWith("video/");
        // A video's frame fills the box; a photo or a page shows whole.
        const QRectF box = video ? QRectF(art).adjusted(0, art.height() * 0.03, 0, -art.height() * 0.03) : QRectF(art);
        const QRectF target = pictureRect(box, px.deviceIndependentSize(), video);
        drawn = target.intersected(box);
        const qreal r = cornerFor(std::min(drawn.width(), drawn.height()));
        QPainterPath clip;
        clip.addRoundedRect(drawn, r, r);
        p->save();
        p->setClipPath(clip, Qt::IntersectClip);
        p->drawPixmap(target, px, QRectF(px.rect()));
        p->restore();
        if (video) {   // a play mark on a dark plate
            const qreal s = std::max(14.0, drawn.height() * 0.33);
            const QRectF plate(drawn.center().x() - s / 2, drawn.center().y() - s / 2, s, s);
            p->setPen(Qt::NoPen);
            p->setBrush(alpha(th.bg, 0.72));
            p->drawRoundedRect(plate, cornerFor(s), cornerFor(s));
            const int g = std::max(8, qRound(s * 0.56));
            p->drawPixmap(QPointF(plate.center().x() - g / 2.0, plate.center().y() - g / 2.0), glyph("play", th.fg, g, dpr));
        }
        if (selected || hover) {
            p->setPen(QPen(selected ? th.accent : alpha(th.fg, 0.35), selected ? 2.5 : 1));
            p->setBrush(Qt::NoBrush);
            const qreal in = selected ? 1.25 : 0.5;
            p->drawRoundedRect(drawn.adjusted(in, in, -in, -in), r, r);
        }
    } else if (const QStringList lines = i.data(FsModel::PeekRole).toStringList(); !lines.isEmpty()) {
        // a page of the file's own first lines
        const QRectF t = tileRect(art);
        drawn = t;
        paintTileBack(p, t, selected, hover);
        QFont f(th.mono);
        f.setPixelSize(std::max(4, qRound(t.width() / 13.5)));
        p->setFont(f);
        const QFontMetricsF fm(f);
        const qreal pad = t.width() * 0.08;
        const QRectF inner = t.adjusted(pad, pad, -pad * 0.6, -pad);
        p->save();
        p->setClipRect(inner);
        p->setPen(alpha(th.fg, 0.82));
        qreal y = inner.top();
        for (const QString &l : lines) {
            if (y + fm.height() > inner.bottom() + 1) break;
            p->drawText(QRectF(inner.left(), y, 4000, fm.height()), Qt::AlignLeft | Qt::AlignVCenter | Qt::TextSingleLine, l);
            y += fm.height();
        }
        p->restore();
    } else {
        // the kind's drawing on a tile, the extension on a badge
        QString mime = i.data(FsModel::MimeRole).toString();
        if (i.data(FsModel::ExecutableRole).toBool() && mime.startsWith("text/")) mime = "application/x-shellscript";
        const QString kind = LineIcons::kindForMime(mime);
        const QColor color = kindColor(kind);
        const QRectF t = tileRect(art);
        drawn = t;
        paintTileBack(p, t, selected, hover);
        const int g = std::max(10, qRound(t.width() * 0.40));
        p->drawPixmap(QPointF(t.center().x() - g / 2.0, t.center().y() - g / 2.0 - (t.width() >= 44 ? t.width() * 0.03 : 0)), glyph(kind, color, g, dpr));
        const QString ext = badge(i.data(Qt::DisplayRole).toString());
        if (!ext.isEmpty() && t.width() >= 44) {
            QFont f = p->font();
            f.setBold(true);
            f.setPixelSize(std::max(7, qRound(t.width() * 0.105)));
            const QFontMetricsF fm(f);
            const qreal bh = fm.height() + 2, bw = fm.horizontalAdvance(ext) + bh * 0.7;
            const QRectF b(t.left() + 1, t.bottom() - bh - t.width() * 0.09, bw, bh);
            p->setPen(Qt::NoPen);
            p->setBrush(color);
            const qreal br = Settings::get().cornerRadius > 0 ? 2 : 0;
            p->drawRoundedRect(b, br, br);
            p->setFont(f);
            p->setPen(th.bg);
            p->drawText(b, Qt::AlignCenter, ext);
        }
    }
    if (unreadable) paintUnreadable(p, drawn);
    if (const int tag = i.data(FsModel::TagRole).toInt(); tag >= 0 && !drawn.isEmpty())
        paintTagDot(p, drawn.topRight() + QPointF(-2, 2), std::clamp(drawn.height() * 0.16, 9.0, 16.0), tag);
    p->restore();
}

void Tiles::paintTagDot(QPainter *p, const QPointF &at, qreal d, int tag)
{
    p->save();
    p->setRenderHint(QPainter::Antialiasing);
    p->setOpacity(1);
    p->setPen(QPen(Theme::get().bg, std::max(1.5, d * 0.16)));
    p->setBrush(Tags::color(tag));
    p->drawEllipse(QRectF(at.x() - d / 2, at.y() - d / 2, d, d));
    p->restore();
}

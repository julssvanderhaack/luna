#include "tags.h"
#include "i18n.h"
#include "theme.h"
#include <QPainter>
#include <QPixmap>
#include <QSettings>

Tags &Tags::get()
{
    static Tags t;
    return t;
}

Tags::Tags()
{
    // "colour|path", most recently tagged first
    for (const QString &e : QSettings("luna", "luna").value("tags/paths").toStringList()) {
        bool ok = false;
        const int c = e.section('|', 0, 0).toInt(&ok);
        const QString p = e.section('|', 1);
        if (!ok || c < 0 || c >= kCount || p.isEmpty() || m_tag.contains(p)) continue;
        m_tag.insert(p, c);
        m_order << p;
    }
}

void Tags::save()
{
    QStringList out;
    for (const QString &p : m_order) out << QString::number(m_tag.value(p)) + '|' + p;
    QSettings("luna", "luna").setValue("tags/paths", out);
}

QString Tags::name(int c)
{
    static const char *names[kCount] = {I18N_NOOP("Rojo"), I18N_NOOP("Naranja"), I18N_NOOP("Amarillo"), I18N_NOOP("Verde"),
                                        I18N_NOOP("Azul"), I18N_NOOP("Morado"), I18N_NOOP("Gris")};
    return c >= 0 && c < kCount ? i18n(names[c]) : QString();
}

QColor Tags::color(int c)
{
    const Theme &t = Theme::get();
    switch (c) {
    case 0: return t.red;
    case 1: return t.orange;
    case 2: return t.yellow;
    case 3: return t.green;
    case 4: return t.blue;
    case 5: return t.magenta;
    default: return t.fgDim;
    }
}

QIcon Tags::icon(int c)
{
    QIcon icon;
    for (int px : {16, 24, 32, 48}) {
        QPixmap pm(px, px);
        pm.fill(Qt::transparent);
        QPainter p(&pm);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(Qt::NoPen);
        p.setBrush(color(c));
        const qreal d = px * 0.6;
        p.drawEllipse(QRectF((px - d) / 2, (px - d) / 2, d, d));
        p.end();
        icon.addPixmap(pm);
    }
    return icon;
}

QString Tags::place(int c) { return "tag:///" + QString::number(c); }

int Tags::fromPlace(const QString &path)
{
    if (!path.startsWith("tag:///")) return -1;
    bool ok = false;
    const int c = path.mid(7).toInt(&ok);
    return ok && c >= 0 && c < kCount ? c : -1;
}

QStringList Tags::paths(int c) const
{
    QStringList out;
    for (const QString &p : m_order)
        if (m_tag.value(p) == c) out << p;
    return out;
}

QList<int> Tags::used() const
{
    bool any[kCount] = {};
    for (int c : m_tag) any[c] = true;
    QList<int> out;
    for (int c = 0; c < kCount; ++c)
        if (any[c]) out << c;
    return out;
}

void Tags::set(const QStringList &paths, int c)
{
    bool any = false;
    for (const QString &p : paths) {
        if (c < 0) {
            if (m_tag.remove(p)) {
                m_order.removeAll(p);
                any = true;
            }
            continue;
        }
        if (m_tag.value(p, -1) == c) continue;
        m_order.removeAll(p);
        m_order.prepend(p);
        m_tag.insert(p, c);
        any = true;
    }
    if (!any) return;
    save();
    emit changed();
}

void Tags::remap(const QList<QPair<QString, QString>> &moves)
{
    // into a new table: in a swap (a→b, b→a) one's new name is the other's old one
    bool any = false;
    QHash<QString, int> tag;
    for (QString &p : m_order) {
        const int c = m_tag.value(p);
        for (const auto &m : moves) {
            QString to;
            if (p == m.first) to = m.second;
            else if (p.startsWith(m.first + '/')) to = m.second + p.mid(m.first.size());   // inside a moved folder
            else continue;
            p = to;
            any = true;
            break;
        }
        tag.insert(p, c);
    }
    if (!any) return;
    m_tag = tag;
    m_order.removeDuplicates();
    save();
    emit changed();
}

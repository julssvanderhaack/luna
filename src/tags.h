// Colour labels on files and folders, kept in Luna's settings by path. Each
// colour is also a place ("tag:///2") that lists what carries it, reached
// from the sidebar's "Etiquetas" section.
#pragma once
#include <QColor>
#include <QHash>
#include <QIcon>
#include <QObject>
#include <QPair>
#include <QStringList>

class Tags : public QObject {
    Q_OBJECT
public:
    static constexpr int kCount = 7;   // rojo, naranja, amarillo, verde, azul, morado, gris
    static Tags &get();
    static QString name(int c);         // "Rojo"
    static QColor color(int c);         // from the Omarchy theme
    static QIcon icon(int c);           // a dot of the colour
    static QString place(int c);        // "tag:///3"
    static int fromPlace(const QString &path);   // -1 if it isn't one
    int of(const QString &path) const { return m_tag.value(path, -1); }
    QStringList paths(int c) const;     // most recently tagged first
    QList<int> used() const;            // colours that something carries, in order
    void set(const QStringList &paths, int c);   // c < 0: take the label off
    // Moves and renames done in Luna keep their label.
    void remap(const QList<QPair<QString, QString>> &moves);

signals:
    void changed();

private:
    Tags();
    void save();
    QStringList m_order;          // tagged paths, most recent first
    QHash<QString, int> m_tag;    // path -> colour
};

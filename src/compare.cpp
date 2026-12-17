#include "compare.h"
#include "fileops.h"
#include "fsmodel.h"
#include "i18n.h"
#include "places.h"
#include "theme.h"
#include <QCheckBox>
#include <QCoreApplication>
#include <QDateTime>
#include <QDir>
#include <QFileInfo>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QLabel>
#include <QMap>
#include <QPointer>
#include <QPushButton>
#include <QThreadPool>
#include <QTreeWidget>
#include <QVBoxLayout>

namespace {
constexpr qint64 kSlack = 2;   // seconds: FAT and some copies round modification times
constexpr int IndexRole = Qt::UserRole + 1;

void walk(const QString &a, const QString &b, const QString &rel, bool hidden, const std::atomic<bool> &cancel, QList<Compare::Item> &out)
{
    if (cancel) return;
    QDir::Filters f = QDir::AllEntries | QDir::NoDotAndDotDot | QDir::System;
    if (hidden) f |= QDir::Hidden;
    auto list = [&](const QString &root) {
        QMap<QString, QFileInfo> m;
        for (const QFileInfo &fi : QDir(rel.isEmpty() ? root : root + '/' + rel).entryInfoList(f)) m.insert(fi.fileName(), fi);
        return m;
    };
    const QMap<QString, QFileInfo> la = list(a), lb = list(b);
    QStringList names = la.keys();
    for (const QString &n : lb.keys())
        if (!la.contains(n)) names << n;
    std::sort(names.begin(), names.end(), [](const QString &x, const QString &y) { return FsModel::collator().compare(x, y) < 0; });
    for (const QString &n : names) {
        const QString r = rel.isEmpty() ? n : rel + '/' + n;
        const bool inA = la.contains(n), inB = lb.contains(n);
        const QFileInfo fa = la.value(n), fb = lb.value(n);
        Compare::Item it;
        it.rel = r;
        if (inA) {
            it.sizeA = fa.isDir() ? -1 : fa.size();
            it.mtimeA = fa.lastModified().toSecsSinceEpoch();
        }
        if (inB) {
            it.sizeB = fb.isDir() ? -1 : fb.size();
            it.mtimeB = fb.lastModified().toSecsSinceEpoch();
        }
        if (inA != inB) {
            it.dir = (inA ? fa : fb).isDir();
            it.state = inA ? Compare::OnlyA : Compare::OnlyB;
        } else if (fa.isDir() && fb.isDir() && !fa.isSymLink() && !fb.isSymLink()) {
            walk(a, b, r, hidden, cancel, out);
            continue;
        } else if (fa.isDir() != fb.isDir()) {
            it.state = Compare::Differs;   // a folder on one side, a file on the other
        } else if (it.sizeA == it.sizeB && std::abs(it.mtimeA - it.mtimeB) <= kSlack) {
            it.state = Compare::Same;
        } else if (it.mtimeA > it.mtimeB + kSlack) {
            it.state = Compare::NewerA;
        } else if (it.mtimeB > it.mtimeA + kSlack) {
            it.state = Compare::NewerB;
        } else {
            it.state = Compare::Differs;
        }
        out << it;
    }
}

QString name(const QString &path)
{
    const QString n = Places::displayName(path);
    return n.isEmpty() ? path : n;
}
} // namespace

QList<Compare::Item> Compare::run(const QString &a, const QString &b, bool hidden, const std::atomic<bool> &cancel)
{
    QList<Item> out;
    walk(a, b, {}, hidden, cancel, out);
    return cancel ? QList<Item>() : out;
}

// ------------------------------------------------------------------ dialog
CompareDialog::CompareDialog(const QString &a, const QString &b, QWidget *parent) : QDialog(parent), m_a(a), m_b(b)
{
    const QString na = name(a), nb = name(b) == na ? b : name(b);
    m_nameA = na;
    m_nameB = nb;
    setWindowTitle(i18n("Comparar «%1» con «%2»").arg(na, nb));
    resize(900, 620);
    auto *v = new QVBoxLayout(this);
    auto *opts = new QHBoxLayout;
    m_hidden = new QCheckBox(i18n("Incluir archivos ocultos"));
    m_same = new QCheckBox(i18n("Mostrar también los iguales"));
    m_again = new QPushButton(i18n("Comparar de nuevo"));
    opts->addWidget(m_hidden);
    opts->addWidget(m_same);
    opts->addStretch();
    opts->addWidget(m_again);
    v->addLayout(opts);
    m_status = new QLabel;
    m_status->setProperty("role", "dim");
    v->addWidget(m_status);
    m_tree = new QTreeWidget;
    m_tree->setHeaderLabels({i18n("Archivo"), na, nb, i18n("Diferencia")});
    m_tree->setRootIsDecorated(false);
    m_tree->setUniformRowHeights(true);
    m_tree->header()->setSectionResizeMode(0, QHeaderView::Stretch);
    for (int c = 1; c < 4; ++c) m_tree->header()->setSectionResizeMode(c, QHeaderView::ResizeToContents);
    v->addWidget(m_tree, 1);
    auto *row = new QHBoxLayout;
    m_toB = new QPushButton(i18n("Copiar a «%1» →").arg(nb));
    m_toA = new QPushButton(i18n("← Copiar a «%1»").arg(na));
    m_both = new QPushButton(i18n("Sincronizar los dos"));
    m_both->setProperty("role", "primary");
    auto *close = new QPushButton(i18n("Cerrar"));
    row->addWidget(m_toA);
    row->addWidget(m_toB);
    row->addStretch();
    row->addWidget(m_both);
    row->addWidget(close);
    v->addLayout(row);
    auto *hint = new QLabel(i18n("Se copia lo marcado que falta en un lado o es más nuevo en el otro; lo más viejo se reemplaza. "
                                 "Nada se borra."));
    hint->setProperty("role", "dim");
    hint->setWordWrap(true);
    v->addWidget(hint);

    connect(close, &QPushButton::clicked, this, &QDialog::reject);
    connect(m_again, &QPushButton::clicked, this, &CompareDialog::start);
    connect(m_hidden, &QCheckBox::toggled, this, &CompareDialog::start);
    connect(m_same, &QCheckBox::toggled, this, [this] { fill(m_items); });
    connect(m_tree, &QTreeWidget::itemChanged, this, &CompareDialog::updateButtons);
    connect(m_toB, &QPushButton::clicked, this, [this] { copy(true, false); });
    connect(m_toA, &QPushButton::clicked, this, [this] { copy(false, true); });
    connect(m_both, &QPushButton::clicked, this, [this] { copy(true, true); });
    start();
}

CompareDialog::~CompareDialog()
{
    if (m_cancel) *m_cancel = true;
}

void CompareDialog::start()
{
    if (m_cancel) *m_cancel = true;
    m_cancel = std::make_shared<std::atomic<bool>>(false);
    m_tree->clear();
    m_status->setText(i18n("Comparando…"));
    m_again->setEnabled(false);
    updateButtons();
    QPointer<CompareDialog> self(this);
    auto cancel = m_cancel;
    QThreadPool::globalInstance()->start([self, cancel, a = m_a, b = m_b, hidden = m_hidden->isChecked()] {
        const QList<Compare::Item> items = Compare::run(a, b, hidden, *cancel);
        QMetaObject::invokeMethod(qApp, [self, cancel, items] {
            if (!self || *cancel) return;
            self->m_items = items;
            self->m_again->setEnabled(true);
            self->fill(items);
        }, Qt::QueuedConnection);
    });
}

void CompareDialog::fill(const QList<Compare::Item> &items)
{
    const Theme &t = Theme::get();
    m_tree->blockSignals(true);
    m_tree->clear();
    int onlyA = 0, onlyB = 0, newerA = 0, newerB = 0, differ = 0, same = 0;
    auto when = [](qint64 s, qint64 size, bool present) {
        if (!present) return QString::fromUtf8("—");
        const QString d = QLocale().toString(QDateTime::fromSecsSinceEpoch(s), QLocale::ShortFormat);
        return size >= 0 ? d + QString::fromUtf8(" · ") + FsModel::formatSize(size) : d;
    };
    for (int i = 0; i < items.size(); ++i) {
        const Compare::Item &it = items[i];
        QString state;
        QColor color = t.fg;
        bool action = true;
        switch (it.state) {
        case Compare::OnlyA: ++onlyA; state = i18n("Solo en «%1»").arg(m_nameA); color = t.green; break;
        case Compare::OnlyB: ++onlyB; state = i18n("Solo en «%1»").arg(m_nameB); color = t.green; break;
        case Compare::NewerA: ++newerA; state = i18n("Más nuevo en «%1»").arg(m_nameA); color = t.yellow; break;
        case Compare::NewerB: ++newerB; state = i18n("Más nuevo en «%1»").arg(m_nameB); color = t.yellow; break;
        case Compare::Differs: ++differ; state = i18n("Distintos, misma fecha"); color = t.red; action = false; break;
        case Compare::Same: ++same; state = i18n("Iguales"); color = t.fgDim; action = false; break;
        }
        if (it.state == Compare::Same && !m_same->isChecked()) continue;
        const bool inA = it.state != Compare::OnlyB, inB = it.state != Compare::OnlyA;
        auto *row = new QTreeWidgetItem(m_tree, {it.dir ? it.rel + '/' : it.rel, when(it.mtimeA, it.sizeA, inA), when(it.mtimeB, it.sizeB, inB), state});
        row->setData(0, IndexRole, i);
        row->setForeground(3, color);
        if (action) {
            row->setFlags(row->flags() | Qt::ItemIsUserCheckable);
            row->setCheckState(0, Qt::Checked);
        } else {
            row->setFlags(row->flags() & ~Qt::ItemIsUserCheckable);
            for (int c = 0; c < 3; ++c) row->setForeground(c, t.fgDim);
            if (it.state == Compare::Differs) row->setToolTip(3, i18n("Tienen la misma fecha y distinto tamaño: decide tú cuál vale."));
        }
    }
    m_tree->blockSignals(false);
    if (onlyA + onlyB + newerA + newerB + differ == 0)
        m_status->setText(items.isEmpty() ? i18n("Las dos carpetas están vacías.") : i18n("Las dos carpetas tienen lo mismo (%1 archivos).").arg(same));
    else
        m_status->setText(i18n("Faltan en «%1»: %2 · faltan en «%3»: %4 · más nuevos en «%5»: %6 · en «%7»: %8 · distintos: %9")
                              .arg(m_nameB).arg(onlyA).arg(m_nameA).arg(onlyB).arg(m_nameA).arg(newerA).arg(m_nameB).arg(newerB)
                              .arg(differ));
    updateButtons();
}

void CompareDialog::updateButtons()
{
    int toB = 0, toA = 0;
    for (int r = 0; r < m_tree->topLevelItemCount(); ++r) {
        QTreeWidgetItem *row = m_tree->topLevelItem(r);
        if (row->checkState(0) != Qt::Checked) continue;
        const Compare::State s = m_items.value(row->data(0, IndexRole).toInt()).state;
        if (s == Compare::OnlyA || s == Compare::NewerA) ++toB;
        if (s == Compare::OnlyB || s == Compare::NewerB) ++toA;
    }
    m_toB->setEnabled(toB > 0 && !m_running);
    m_toA->setEnabled(toA > 0 && !m_running);
    m_both->setEnabled(toA + toB > 0 && !m_running);
}

void CompareDialog::copy(bool toB, bool toA)
{
    QStringList srcAB, dstAB, srcBA, dstBA;
    for (int r = 0; r < m_tree->topLevelItemCount(); ++r) {
        QTreeWidgetItem *row = m_tree->topLevelItem(r);
        if (row->checkState(0) != Qt::Checked) continue;
        const Compare::Item &it = m_items.at(row->data(0, IndexRole).toInt());
        if (toB && (it.state == Compare::OnlyA || it.state == Compare::NewerA)) {
            srcAB << m_a + '/' + it.rel;
            dstAB << m_b + '/' + it.rel;
        }
        if (toA && (it.state == Compare::OnlyB || it.state == Compare::NewerB)) {
            srcBA << m_b + '/' + it.rel;
            dstBA << m_a + '/' + it.rel;
        }
    }
    auto launch = [this](const QStringList &src, const QStringList &dst) {
        if (src.isEmpty()) return;
        for (const QString &d : dst) QDir().mkpath(QFileInfo(d).absolutePath());   // a file deep in a folder both have
        Job *j = FileOps::get().copyTo(src, dst, true);
        ++m_running;
        connect(j, &Job::finished, this, [this](const QStringList &errors) {
            if (--m_running == 0) start();   // compare again: what is left
            if (!errors.isEmpty()) m_status->setText(errors.join('\n'));
        });
    };
    launch(srcAB, dstAB);
    launch(srcBA, dstBA);
    updateButtons();
}

#include "dupes.h"
#include "fileops.h"
#include "fsmodel.h"
#include "i18n.h"
#include "theme.h"
#include <QCheckBox>
#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDateTime>
#include <QDialogButtonBox>
#include <QDir>
#include <QDirIterator>
#include <QFile>
#include <QFileInfo>
#include <QHBoxLayout>
#include <QHash>
#include <QHeaderView>
#include <QLabel>
#include <QMap>
#include <QPointer>
#include <QPushButton>
#include <QSpinBox>
#include <QThreadPool>
#include <QTreeWidget>
#include <QVBoxLayout>
#include <QSet>
#include <sys/stat.h>

namespace {
// Empty when the file could not be read: never a copy of anything.
QByteArray hashOf(const QString &path, qint64 limit, const std::atomic<bool> &cancel)
{
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly)) return {};
    QCryptographicHash h(QCryptographicHash::Blake2b_256);
    qint64 left = limit < 0 ? f.size() : limit;
    QByteArray buf;
    while (left > 0 && !cancel) {
        buf = f.read(std::min<qint64>(left, 1 << 20));
        if (f.error() != QFileDevice::NoError || (buf.isEmpty() && limit < 0)) return {};   // not read whole
        if (buf.isEmpty()) break;
        h.addData(buf);
        left -= buf.size();
    }
    return h.result();
}

constexpr int PathRole = Qt::UserRole + 1;
} // namespace

QList<Dupes::Group> Dupes::find(const QString &root, bool hidden, qint64 minSize, const std::atomic<bool> &cancel,
                                const std::function<void(int)> &progress)
{
    QMap<qint64, QStringList> bySize;
    QDir::Filters filters = QDir::Files | QDir::NoSymLinks | QDir::Readable;
    if (hidden) filters |= QDir::Hidden;
    QDirIterator it(root, filters, QDirIterator::Subdirectories);
    int seen = 0;
    while (it.hasNext() && !cancel) {
        const QFileInfo fi = it.nextFileInfo();
        if (!hidden && fi.absoluteFilePath().mid(root.size()).contains("/.")) continue;   // inside a hidden folder
        if (fi.size() < std::max<qint64>(1, minSize)) continue;
        bySize[fi.size()] << fi.absoluteFilePath();
        if (progress && ++seen % 500 == 0) progress(seen);
    }
    if (progress) progress(seen);
    QList<Group> out;
    for (auto s = bySize.constBegin(); s != bySize.constEnd() && !cancel; ++s) {
        if (s.value().size() < 2) continue;
        // the start of each file, then the whole of those that still match
        QHash<QByteArray, QStringList> byHead;
        QSet<QPair<quint64, quint64>> inodes;   // hard links are one file: trashing one frees nothing
        for (const QString &p : s.value()) {
            struct stat st;
            if (::stat(QFile::encodeName(p).constData(), &st) != 0) continue;
            if (const QPair<quint64, quint64> id(st.st_dev, st.st_ino); inodes.contains(id)) continue;
            else inodes.insert(id);
            if (const QByteArray h = hashOf(p, 64 * 1024, cancel); !h.isEmpty()) byHead[h] << p;
        }
        for (const QStringList &same : std::as_const(byHead)) {
            if (same.size() < 2) continue;
            QHash<QByteArray, QStringList> byAll;
            if (s.key() <= 64 * 1024) byAll.insert("head", same);   // the head was all of it
            else
                for (const QString &p : same)
                    if (const QByteArray h = hashOf(p, -1, cancel); !h.isEmpty()) byAll[h] << p;
            for (QStringList copies : std::as_const(byAll)) {
                if (copies.size() < 2) continue;
                std::sort(copies.begin(), copies.end(), [](const QString &a, const QString &b) {
                    const QDateTime ma = QFileInfo(a).lastModified(), mb = QFileInfo(b).lastModified();
                    return ma != mb ? ma < mb : a < b;
                });
                out.append({s.key(), copies});
            }
        }
    }
    if (cancel) return {};
    // what frees the most space first
    std::stable_sort(out.begin(), out.end(), [](const Group &a, const Group &b) { return a.size * (a.paths.size() - 1) > b.size * (b.paths.size() - 1); });
    return out;
}

// ------------------------------------------------------------------ dialog
DupesDialog::DupesDialog(const QString &folder, QWidget *parent) : QDialog(parent), m_folder(folder)
{
    setWindowTitle(i18n("Duplicados en «%1»").arg(QFileInfo(folder).fileName().isEmpty() ? folder : QFileInfo(folder).fileName()));
    resize(820, 600);
    auto *v = new QVBoxLayout(this);
    auto *opts = new QHBoxLayout;
    m_hidden = new QCheckBox(i18n("Incluir archivos ocultos"));
    m_min = new QSpinBox;
    m_min->setRange(0, 1 << 20);
    m_min->setValue(1);
    m_min->setSuffix(" KB");
    m_min->setPrefix(i18n("a partir de "));
    m_search = new QPushButton(i18n("Buscar de nuevo"));
    opts->addWidget(m_hidden);
    opts->addWidget(m_min);
    opts->addStretch();
    opts->addWidget(m_search);
    v->addLayout(opts);
    m_status = new QLabel;
    m_status->setProperty("role", "dim");
    v->addWidget(m_status);
    m_tree = new QTreeWidget;
    m_tree->setHeaderLabels({i18n("Archivo"), i18n("Modificado")});
    m_tree->header()->setSectionResizeMode(0, QHeaderView::Stretch);
    m_tree->header()->setSectionResizeMode(1, QHeaderView::ResizeToContents);
    m_tree->setUniformRowHeights(true);
    v->addWidget(m_tree, 1);
    auto *row = new QHBoxLayout;
    auto *keep = new QPushButton(i18n("Marcar todos menos el más antiguo"));
    auto *none = new QPushButton(i18n("No marcar ninguno"));
    m_trash = new QPushButton;
    m_trash->setProperty("role", "primary");
    auto *close = new QPushButton(i18n("Cerrar"));
    row->addWidget(keep);
    row->addWidget(none);
    row->addStretch();
    row->addWidget(m_trash);
    row->addWidget(close);
    v->addLayout(row);

    connect(close, &QPushButton::clicked, this, &QDialog::reject);
    connect(m_search, &QPushButton::clicked, this, &DupesDialog::start);
    connect(keep, &QPushButton::clicked, this, &DupesDialog::markAllButOldest);
    connect(none, &QPushButton::clicked, this, [this] {
        m_filling = true;
        for (QTreeWidgetItemIterator it(m_tree); *it; ++it)
            if ((*it)->parent()) (*it)->setCheckState(0, Qt::Unchecked);
        m_filling = false;
        updateButton();
    });
    connect(m_tree, &QTreeWidget::itemChanged, this, [this] {
        if (!m_filling) updateButton();
    });
    connect(m_tree, &QTreeWidget::itemDoubleClicked, this, [this](QTreeWidgetItem *it) {
        const QString p = it->data(0, PathRole).toString();
        if (!p.isEmpty()) emit reveal(p);
    });
    connect(m_trash, &QPushButton::clicked, this, [this] {
        const QStringList paths = marked();
        if (paths.isEmpty()) return;
        QList<QPair<QString, QString>> done;
        const QStringList errors = FileOps::get().trash(paths, &done);   // can be undone (Ctrl+Z)
        QSet<QString> gone;
        for (const auto &d : done) gone.insert(d.first);
        // drop what went, and groups left with a single file
        for (int g = m_tree->topLevelItemCount() - 1; g >= 0; --g) {
            QTreeWidgetItem *group = m_tree->topLevelItem(g);
            for (int k = group->childCount() - 1; k >= 0; --k)
                if (gone.contains(group->child(k)->data(0, PathRole).toString())) delete group->takeChild(k);
            if (group->childCount() < 2) delete m_tree->takeTopLevelItem(g);
        }
        m_status->setText(errors.isEmpty() ? i18n("%1 archivo(s) movidos a la papelera").arg(done.size()) : errors.join('\n'));
        updateButton();
    });
    start();
}

DupesDialog::~DupesDialog()
{
    if (m_cancel) *m_cancel = true;
}

void DupesDialog::start()
{
    if (m_cancel) *m_cancel = true;
    m_cancel = std::make_shared<std::atomic<bool>>(false);
    m_tree->clear();
    m_search->setEnabled(false);
    m_status->setText(i18n("Buscando…"));
    updateButton();
    QPointer<DupesDialog> self(this);
    auto cancel = m_cancel;
    const QString root = m_folder;
    const bool hidden = m_hidden->isChecked();
    const qint64 min = qint64(m_min->value()) * 1024;
    QThreadPool::globalInstance()->start([self, cancel, root, hidden, min] {
        auto post = [self, cancel](auto fn) {
            QMetaObject::invokeMethod(qApp, [self, cancel, fn] {
                if (self && !*cancel) fn(self.data());
            }, Qt::QueuedConnection);
        };
        const QList<Dupes::Group> groups = Dupes::find(root, hidden, min, *cancel, [&post](int n) {
            post([n](DupesDialog *d) { d->m_status->setText(i18n("Buscando… %1 archivos vistos").arg(n)); });
        });
        post([groups](DupesDialog *d) { d->fill(groups); });
    });
}

void DupesDialog::fill(const QList<Dupes::Group> &groups)
{
    m_search->setEnabled(true);
    m_filling = true;
    m_tree->clear();
    QFont bold = m_tree->font();
    bold.setBold(true);
    qint64 waste = 0;
    for (const Dupes::Group &g : groups) {
        waste += g.size * (g.paths.size() - 1);
        auto *top = new QTreeWidgetItem(m_tree, {i18n("%1 copias · %2 cada una").arg(g.paths.size()).arg(FsModel::formatSize(g.size))});
        top->setFont(0, bold);
        top->setFlags(Qt::ItemIsEnabled);
        for (const QString &p : g.paths) {
            QString rel = p.mid(m_folder.size());
            if (rel.startsWith('/')) rel.remove(0, 1);
            auto *it = new QTreeWidgetItem(top, {rel, QLocale().toString(QFileInfo(p).lastModified(), QLocale::ShortFormat)});
            it->setData(0, PathRole, p);
            it->setToolTip(0, p);
            it->setFlags(Qt::ItemIsEnabled | Qt::ItemIsUserCheckable | Qt::ItemIsSelectable);
            it->setCheckState(0, Qt::Unchecked);
        }
    }
    m_tree->expandAll();
    m_filling = false;
    markAllButOldest();
    m_status->setText(groups.isEmpty() ? i18n("No hay archivos repetidos.")
                                       : i18n("%1 grupos de archivos iguales; quitando las copias se liberarían %2.")
                                             .arg(groups.size())
                                             .arg(FsModel::formatSize(waste)));
}

void DupesDialog::markAllButOldest()
{
    m_filling = true;
    for (int g = 0; g < m_tree->topLevelItemCount(); ++g) {
        QTreeWidgetItem *group = m_tree->topLevelItem(g);
        for (int k = 0; k < group->childCount(); ++k) group->child(k)->setCheckState(0, k == 0 ? Qt::Unchecked : Qt::Checked);
    }
    m_filling = false;
    updateButton();
}

QStringList DupesDialog::marked() const
{
    QStringList out;
    for (QTreeWidgetItemIterator it(m_tree); *it; ++it)
        if ((*it)->parent() && (*it)->checkState(0) == Qt::Checked) out << (*it)->data(0, PathRole).toString();
    return out;
}

void DupesDialog::updateButton()
{
    qint64 bytes = 0;
    int n = 0;
    bool wholeGroup = false;   // never every copy of something
    for (int g = 0; g < m_tree->topLevelItemCount(); ++g) {
        QTreeWidgetItem *group = m_tree->topLevelItem(g);
        int checked = 0;
        for (int k = 0; k < group->childCount(); ++k)
            if (group->child(k)->checkState(0) == Qt::Checked) {
                ++checked;
                bytes += QFileInfo(group->child(k)->data(0, PathRole).toString()).size();
            }
        n += checked;
        wholeGroup |= checked > 0 && checked == group->childCount();
    }
    m_trash->setText(n ? i18n("Mover %1 a la papelera (%2)").arg(n).arg(FsModel::formatSize(bytes)) : i18n("Mover a la papelera"));
    m_trash->setEnabled(n > 0 && !wholeGroup);
    m_trash->setToolTip(wholeGroup ? i18n("Deja al menos una copia de cada grupo sin marcar") : QString());
}

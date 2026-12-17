#include "pane.h"
#include "procs.h"
#include "admin.h"
#include "archives.h"
#include "properties.h"
#include "remote.h"
#include "crypto.h"
#include "gitmenu.h"
#include "i18n.h"
#include "apps.h"
#include "fileops.h"
#include "fsmodel.h"
#include "icons.h"
#include "places.h"
#include "preview.h"
#include "theme.h"
#include "tiles.h"
#include "tags.h"
#include "dupes.h"
#include "compare.h"
#include "actions.h"
#include "renamedialog.h"
#include "groupview.h"
#include "undo.h"
#include <utility>
#include <QActionGroup>
#include <QApplication>
#include <QClipboard>
#include <QColumnView>
#include <QDateTime>
#include <QLocale>
#include <QDir>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QInputDialog>
#include <QContextMenuEvent>
#include <QFileDialog>
#include <QSettings>
#include <QStandardPaths>
#include <QCursor>
#include <QKeyEvent>
#include <QLabel>
#include <QLineEdit>
#include <QListView>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMenu>
#include <QMessageBox>
#include <QMimeDatabase>
#include <QPointer>
#include <functional>
#include <memory>
#include <QProcess>
#include <QRegularExpression>
#include <QPushButton>
#include <QPainter>
#include <QSet>
#include <QStackedWidget>
#include <QStyledItemDelegate>
#include <QTextLayout>
#include <QStorageInfo>
#include <QThreadPool>
#include <QTimer>
#include <QToolButton>
#include <QTreeView>
#include <QUrl>
#include <QVBoxLayout>
#include <sys/stat.h>
#include <unistd.h>

namespace {
// Icon view items: icon on top, name wrapped to three lines (elided only on
// the last one, like Nautilus) and a rounded accent highlight.
class IconDelegate : public QStyledItemDelegate {
public:
    using QStyledItemDelegate::QStyledItemDelegate;
    int iconSize = 64;
    QSize grid;
    // The "Files" icon style: Tiles draws the art in a box of this size, the
    // name takes two lines and a dimmer line under it says how many items a
    // folder holds, or a file's size and date.
    bool tiles = false;
    QSize art;
    static constexpr int kArtTop = 10, kArtGap = 9, kDetailGap = 2;
    static QFont detailFont(QFont f)
    {
        f.setPointSizeF(std::max(6.0, f.pointSizeF() * 0.88));
        return f;
    }
    // "22 elementos" for a folder (nothing until they are counted),
    // "2,0 MB · 14/09/26" for a file.
    static QString detail(const QModelIndex &i)
    {
        const QString size = i.sibling(i.row(), FsModel::Size).data(Qt::DisplayRole).toString();
        if (i.data(FsModel::IsDirRole).toBool()) return i.data(FsModel::SizeRole).toLongLong() == 0 ? i18n("Vacía") : size;
        // The date in numbers, DD/MM/YY: always eight characters, so it fits under a tile.
        const qint64 secs = i.data(FsModel::MtimeRole).toLongLong();
        if (secs <= 0) return size;
        return size + QString::fromUtf8(" · ") + QDateTime::fromSecsSinceEpoch(secs).toString("dd/MM/yy");
    }
    struct Wrapped {
        QStringList lines;
        int width = 0;   // widest line
    };
    // Laying out text is the costly part, and the view asks for every item's
    // size on each relayout: remember the result per name.
    const Wrapped &wrapped(const QString &name, const QFont &font, int tw) const
    {
        if (tw != m_cacheWidth || font != m_cacheFont || tiles != m_cacheTiles || m_cache.size() > 50000) {
            m_cache.clear();
            m_cacheWidth = tw;
            m_cacheFont = font;
            m_cacheTiles = tiles;
        }
        auto it = m_cache.find(name);
        if (it == m_cache.end()) {
            Wrapped w;
            w.lines = tiles ? wrapLines(name, font, tw, 2, Qt::ElideRight) : wrapLines(name, font, tw);
            QFontMetrics fm(font);
            for (const QString &l : w.lines) w.width = std::max(w.width, fm.horizontalAdvance(l));
            it = m_cache.insert(name, w);
        }
        return *it;
    }
    // The item is only as big as what is drawn, so the gaps between icons
    // count as empty space (background menu, rubber-band selection).
    static QStringList wrapLines(const QString &name, const QFont &font, int tw, int maxLines = 3, Qt::TextElideMode elide = Qt::ElideMiddle)
    {
        QFontMetrics fm(font);
        QStringList lines;
        QTextLayout layout(name, font);
        QTextOption to(Qt::AlignHCenter);
        to.setWrapMode(QTextOption::WrapAtWordBoundaryOrAnywhere);
        layout.setTextOption(to);
        layout.beginLayout();
        while (lines.size() < maxLines) {
            QTextLine l = layout.createLine();
            if (!l.isValid()) break;
            l.setLineWidth(tw);
            if (lines.size() == maxLines - 1) {
                lines << fm.elidedText(name.mid(l.textStart()), elide, tw);
                break;
            }
            lines << name.mid(l.textStart(), l.textLength()).trimmed();
        }
        layout.endLayout();
        return lines;
    }
    QSize sizeHint(const QStyleOptionViewItem &o, const QModelIndex &i) const override
    {
        const Wrapped &wr = wrapped(i.data(Qt::DisplayRole).toString(), o.font, grid.width() - 14);
        if (tiles) {
            const QFontMetrics dfm(detailFont(o.font));
            // room for a short detail line whatever it says: it arrives later (folders are counted in the background)
            const int w = std::max({art.width(), wr.width, std::min(dfm.averageCharWidth() * 19, grid.width() - 14)});
            return QSize(std::min(w + 14, grid.width() - 6),
                         2 + kArtTop + art.height() + kArtGap + int(wr.lines.size()) * QFontMetrics(o.font).height() + kDetailGap + dfm.height() + 4);
        }
        const int w = std::max(iconSize, wr.width);
        return QSize(std::min(w + 14, grid.width() - 6), iconSize + 14 + int(wr.lines.size()) * QFontMetrics(o.font).height());
    }
    QRect textRect(const QRect &r) const
    {
        if (tiles) {
            const int top = 2 + kArtTop + art.height() + kArtGap;
            return QRect(r.left() + 4, r.top() + top, r.width() - 8, r.height() - top - 2);
        }
        return QRect(r.left() + 4, r.top() + iconSize + 10, r.width() - 8, r.height() - iconSize - 12);
    }
    void paintTile(QPainter *p, const QStyleOptionViewItem &o, const QModelIndex &i) const
    {
        const Theme &th = Theme::get();
        const QRect r = o.rect.adjusted(2, 2, -2, -2);
        const bool sel = o.state & QStyle::State_Selected, hover = o.state & QStyle::State_MouseOver;
        Tiles::paint(p, QRect(r.left() + (r.width() - art.width()) / 2, r.top() + kArtTop, art.width(), art.height()), i, sel, hover);
        p->save();
        const QFontMetrics fm(o.font);
        const int tw = r.width() - 8;
        const QStringList lines = wrapped(i.data(Qt::DisplayRole).toString(), o.font, std::max(tw, grid.width() - 14)).lines;
        const QVariant fgv = i.data(Qt::ForegroundRole);   // hidden, broken link, git state
        p->setPen(sel ? th.accent : fgv.isValid() ? fgv.value<QColor>() : th.fg);
        p->setFont(o.font);
        int y = r.top() + kArtTop + art.height() + kArtGap;
        for (const QString &l : lines) {
            p->drawText(QRect(r.left() + 4, y, tw, fm.height()), Qt::AlignHCenter | Qt::AlignVCenter, l);
            y += fm.height();
        }
        const QFont df = detailFont(o.font);
        const QFontMetrics dfm(df);
        p->setFont(df);
        p->setPen(th.fgDim);
        p->drawText(QRect(r.left() + 4, y + kDetailGap, tw, dfm.height()), Qt::AlignHCenter | Qt::AlignVCenter,
                    dfm.elidedText(detail(i), Qt::ElideRight, tw));
        p->restore();
    }
    void paint(QPainter *p, const QStyleOptionViewItem &o, const QModelIndex &i) const override
    {
        if (tiles) return paintTile(p, o, i);
        const Theme &th = Theme::get();
        p->save();
        p->setRenderHint(QPainter::Antialiasing);
        QRect r = o.rect.adjusted(2, 2, -2, -2);
        const bool sel = o.state & QStyle::State_Selected, hover = o.state & QStyle::State_MouseOver;
        QFontMetrics fm(o.font);
        const int tw = r.width() - 8;
        const QStringList lines = wrapped(i.data(Qt::DisplayRole).toString(), o.font, std::max(tw, grid.width() - 14)).lines;
        const int textH = lines.size() * fm.height();
        QRect bg(r.left(), r.top(), r.width(), iconSize + 14 + textH);
        if (sel || hover) {
            QColor c = th.accent;
            c.setAlpha(sel ? 75 : 28);
            p->setPen(Qt::NoPen);
            p->setBrush(c);
            p->drawRoundedRect(bg, 3, 3);
        }
        QIcon icon = i.data(Qt::DecorationRole).value<QIcon>();
        QRect ir(r.left() + (r.width() - iconSize) / 2, r.top() + 6, iconSize, iconSize);
        QSize actual = icon.actualSize(QSize(iconSize, iconSize));
        QPixmap px = icon.pixmap(actual.isValid() ? actual : QSize(iconSize, iconSize), p->device()->devicePixelRatioF());
        if (!px.isNull()) {
            QSizeF s = px.deviceIndependentSize();
            s.scale(iconSize, iconSize, Qt::KeepAspectRatio);
            QRectF target(ir.left() + (iconSize - s.width()) / 2, ir.bottom() - s.height(), s.width(), s.height());
            p->drawPixmap(target.toRect(), px);
            if (const int tag = i.data(FsModel::TagRole).toInt(); tag >= 0)
                Tiles::paintTagDot(p, target.topRight() + QPointF(-2, 2), std::clamp(iconSize * 0.18, 8.0, 16.0), tag);
        }
        QVariant fgv = i.data(Qt::ForegroundRole);
        p->setPen(fgv.isValid() ? fgv.value<QColor>() : th.fg);
        if (sel) p->setPen(th.fg);
        p->setFont(o.font);
        int y = r.top() + iconSize + 10;
        for (const QString &l : lines) {
            p->drawText(QRect(r.left() + 4, y, tw, fm.height()), Qt::AlignHCenter | Qt::AlignVCenter, l);
            y += fm.height();
        }
        p->restore();
    }
    void updateEditorGeometry(QWidget *editor, const QStyleOptionViewItem &o, const QModelIndex &) const override
    {
        editor->setGeometry(textRect(o.rect).adjusted(-2, -2, 2, 0).intersected(o.rect.adjusted(0, 0, 0, 20)));
    }

private:
    mutable QHash<QString, Wrapped> m_cache;
    mutable int m_cacheWidth = -1;
    mutable bool m_cacheTiles = false;
    mutable QFont m_cacheFont;
};
} // namespace

namespace {
// List, compact and column views: the colour label's dot just after the name.
class TagDotDelegate : public QStyledItemDelegate {
public:
    using QStyledItemDelegate::QStyledItemDelegate;
    void paint(QPainter *p, const QStyleOptionViewItem &o, const QModelIndex &i) const override
    {
        QStyledItemDelegate::paint(p, o, i);
        const int tag = i.column() == 0 ? i.data(FsModel::TagRole).toInt() : -1;
        if (tag < 0) return;
        QStyleOptionViewItem opt = o;
        initStyleOption(&opt, i);
        const QWidget *w = opt.widget;
        const QStyle *style = w ? w->style() : QApplication::style();
        const QRect text = style->subElementRect(QStyle::SE_ItemViewItemText, &opt, w);
        const int tw = std::min(opt.fontMetrics.horizontalAdvance(opt.text), text.width());
        const qreal d = std::clamp(text.height() * 0.42, 6.0, 10.0);
        const qreal x = std::min<qreal>(text.left() + tw + 6 + d / 2, o.rect.right() - d / 2 - 2);
        Tiles::paintTagDot(p, QPointF(x, text.center().y() + 0.5), d, tag);
    }
};
} // namespace

// git status, thumbnails… still running must not report to a half-gone pane
Pane::~Pane() { stopChildProcesses(this); }

Pane::Pane(QWidget *parent) : QFrame(parent)
{
    setProperty("role", "pane");
    setAttribute(Qt::WA_StyledBackground);   // the split view's tile frame comes from the style sheet
    auto *v = new QVBoxLayout(this);
    v->setContentsMargins(0, 0, 0, 0);
    v->setSpacing(2);

    // Slim per-pane header, only shown in split view
    m_title = new QWidget;
    m_title->setObjectName("paneTitle");
    m_title->setAttribute(Qt::WA_StyledBackground);
    auto *th = new QHBoxLayout(m_title);
    th->setContentsMargins(8, 3, 8, 3);
    m_titleLabel = new QLabel;
    m_titleLabel->setTextFormat(Qt::RichText);
    // A rich-text label is as wide as its whole text at least: a long path
    // made each split pane demand ~500 px and pushed the window wider than
    // its tile, cutting the header's menu button off. It shrinks freely and
    // updateTitle() elides the text instead.
    m_titleLabel->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    th->addWidget(m_titleLabel, 1);
    m_title->installEventFilter(this);
    m_title->hide();
    v->addWidget(m_title);

    m_trashBar = new QWidget;
    auto *tb = new QHBoxLayout(m_trashBar);
    tb->setContentsMargins(8, 2, 4, 2);
    auto *tl = new QLabel(i18n("Papelera: los elementos se pueden restaurar a su ubicación original."));
    tl->setProperty("role", "dim");
    tb->addWidget(tl, 1);
    auto *empty = new QPushButton(Icons::get().ui("trash"), i18n("Vaciar papelera"));
    connect(empty, &QPushButton::clicked, this, [this] { FileOps::askEmptyTrash(this); });
    tb->addWidget(empty);
    m_trashBar->hide();
    v->addWidget(m_trashBar);

    m_model = new FsModel(this);
    m_proxy = new SortProxy(this);
    m_proxy->setSourceModel(m_model);
    m_selection = new QItemSelectionModel(m_proxy, this);

    m_stack = new QStackedWidget;
    m_icons = new GroupedIconView;
    m_icons->setViewMode(QListView::IconMode);
    m_icons->setMovement(QListView::Static);
    m_icons->setResizeMode(QListView::Adjust);
    m_icons->setWordWrap(true);
    m_icons->setUniformItemSizes(false);
    m_icons->setLayoutMode(QListView::Batched);
    m_icons->setBatchSize(400);
    m_icons->setSpacing(4);
    m_icons->setTextElideMode(Qt::ElideMiddle);
    m_icons->setItemDelegate(new IconDelegate(m_icons));
    m_compact = new QListView;
    m_compact->setViewMode(QListView::ListMode);
    m_compact->setFlow(QListView::TopToBottom);
    m_compact->setWrapping(true);
    m_compact->setResizeMode(QListView::Adjust);
    m_compact->setUniformItemSizes(true);
    m_compact->setSpacing(1);
    m_compact->setTextElideMode(Qt::ElideMiddle);
    auto makeTree = [](bool tree) {
        auto *t = new QTreeView;
        t->setRootIsDecorated(tree);
        t->setItemsExpandable(tree);
        t->setUniformRowHeights(true);
        t->setSortingEnabled(true);
        t->setAlternatingRowColors(false);
        t->setAllColumnsShowFocus(true);
        t->setExpandsOnDoubleClick(false);
        t->header()->setStretchLastSection(false);
        t->header()->setSectionsMovable(true);
        t->setTextElideMode(Qt::ElideMiddle);
        return t;
    };
    m_list = makeTree(false);
    m_details = makeTree(false);
    m_tree = makeTree(true);
    m_columns = new QColumnView;
    for (QTreeView *t : {m_list, m_details, m_tree}) t->setItemDelegateForColumn(0, new TagDotDelegate(t));
    m_compact->setItemDelegate(new TagDotDelegate(m_compact));
    m_columns->setItemDelegate(new TagDotDelegate(m_columns));
    m_columns->setResizeGripsVisible(true);
    for (QAbstractItemView *w : {static_cast<QAbstractItemView *>(m_icons), static_cast<QAbstractItemView *>(m_compact),
                                 static_cast<QAbstractItemView *>(m_list), static_cast<QAbstractItemView *>(m_details),
                                 static_cast<QAbstractItemView *>(m_tree), static_cast<QAbstractItemView *>(m_columns)}) {
        setupView(w);
        m_stack->addWidget(w);
    }
    for (QTreeView *t : {m_list, m_details, m_tree}) {
        t->header()->setSectionResizeMode(FsModel::Name, QHeaderView::Stretch);
        t->setColumnWidth(FsModel::Size, 130);
        t->setColumnWidth(FsModel::Type, 150);
        t->setColumnWidth(FsModel::Modified, 140);
        t->setColumnWidth(FsModel::Permissions, 110);
        t->setColumnWidth(FsModel::Owner, 100);
        connect(t->header(), &QHeaderView::sortIndicatorChanged, this, [](int col, Qt::SortOrder o) {
            Settings &s = Settings::get();
            if (s.sortColumn == col && s.sortDescending == (o == Qt::DescendingOrder)) return;
            s.sortColumn = col;
            s.sortDescending = o == Qt::DescendingOrder;
            s.changed();
        });
    }
    for (int c : {FsModel::Type, FsModel::Permissions, FsModel::Owner}) m_list->hideColumn(c);
    for (int c : {FsModel::Type, FsModel::Permissions, FsModel::Owner}) m_tree->hideColumn(c);

    auto *body = new QWidget;
    auto *bl = new QVBoxLayout(body);
    bl->setContentsMargins(0, 0, 0, 0);
    bl->addWidget(m_stack);
    v->addWidget(body, 1);
    m_overlay = new QLabel(body);
    m_overlay->setAlignment(Qt::AlignCenter);
    m_overlay->setProperty("role", "dim");
    m_overlay->setAttribute(Qt::WA_TransparentForMouseEvents);
    m_overlay->setStyleSheet("background: transparent; font-size: 15px;");
    m_overlay->hide();
    m_adminBtn = new QPushButton(body);
    m_adminBtn->setIcon(Icons::get().ui("lock"));
    m_adminBtn->hide();
    connect(m_adminBtn, &QPushButton::clicked, this, [this] {
        if (isAdmin()) m_model->setRoot(m_path);   // try again: polkit asks again
        else openAsAdmin();
    });
    body->installEventFilter(this);
    // Root's folders are not watched (no inotify through GVFS): show what a
    // copy, move or delete changed when it ends.
    connect(&FileOps::get(), &FileOps::jobStarted, this, [this](Job *j) {
        connect(j, &Job::finished, this, [this] {
            if (isAdmin()) m_model->refresh();
        });
    });

    m_filterBar = new QWidget;
    auto *fb = new QHBoxLayout(m_filterBar);
    fb->setContentsMargins(0, 2, 0, 0);
    auto *fi = new QLabel;
    fi->setPixmap(Icons::get().ui("search").pixmap(16, 16));
    fb->addWidget(fi);
    m_filter = new QLineEdit;
    m_filter->setPlaceholderText(i18n("Filtrar por nombre (Intro busca en subcarpetas)"));
    m_filter->installEventFilter(this);
    fb->addWidget(m_filter, 1);
    m_recursive = new QToolButton;
    m_recursive->setText(i18n("Subcarpetas"));
    m_recursive->setCheckable(true);
    m_recursive->setChecked(Settings::get().searchRecursiveDefault);
    m_recursive->setToolTip(i18n("Buscar también dentro de las subcarpetas"));
    fb->addWidget(m_recursive);
    m_contents = new QToolButton;
    m_contents->setText(i18n("Contenido"));
    m_contents->setCheckable(true);
    m_contents->setToolTip(i18n("Buscar el texto dentro de los archivos (incluye subcarpetas)"));
    fb->addWidget(m_contents);
    // Date and size limits, on top of the name filter or search
    m_limitsBtn = new QToolButton;
    m_limitsBtn->setText(i18n("Filtros"));
    m_limitsBtn->setPopupMode(QToolButton::InstantPopup);
    m_limitsBtn->setToolTip(i18n("Filtrar por fecha de modificación y tamaño"));
    auto *limits = new QMenu(m_limitsBtn);
    auto addGroup = [this, limits](const QString &title, const QStringList &labels, int *field) {
        limits->addSection(title);
        auto *group = new QActionGroup(limits);
        for (int i = 0; i < labels.size(); ++i) {
            QAction *a = limits->addAction(labels[i], this, [this, field, i] {
                *field = i;
                applyLimits();
            });
            a->setCheckable(true);
            a->setChecked(i == 0);
            group->addAction(a);
        }
    };
    addGroup(i18n("Modificado"), {i18n("En cualquier fecha"), i18n("Hoy"), i18n("Últimos 7 días"), i18n("Últimos 30 días"), i18n("Este año")}, &m_dateLimit);
    addGroup(i18n("Tamaño"), {i18n("Cualquier tamaño"), i18n("Menos de 1 MB"), i18n("Más de 1 MB"), i18n("Más de 100 MB"), i18n("Más de 1 GB")}, &m_sizeLimit);
    m_limitsBtn->setMenu(limits);
    fb->addWidget(m_limitsBtn);
    auto *fc = new QToolButton;
    fc->setIcon(Icons::get().ui("close"));
    connect(fc, &QToolButton::clicked, this, &Pane::closeFilter);
    fb->addWidget(fc);
    m_filterBar->hide();
    v->addWidget(m_filterBar);
    auto *searchTimer = new QTimer(this);
    searchTimer->setSingleShot(true);
    searchTimer->setInterval(350);
    connect(searchTimer, &QTimer::timeout, this, [this] {
        const QString t = m_filter->text().trimmed();
        if (recursiveSearch() && t.size() >= (m_contents->isChecked() ? 3 : 2)) m_model->startSearch(t, m_contents->isChecked());
    });
    connect(m_filter, &QLineEdit::textChanged, this, [this, searchTimer](const QString &t) {
        if (recursiveSearch()) {
            searchTimer->start();
        } else {
            m_proxy->setQuickFilter(t);
            updateStatus();
            updateOverlay();
        }
    });
    connect(m_filter, &QLineEdit::returnPressed, this, [this, searchTimer] {
        if (isVirtual()) return;   // a list of files, not a folder tree
        if (!m_recursive->isChecked()) m_recursive->setChecked(true);
        searchTimer->stop();
        if (!m_filter->text().trimmed().isEmpty()) m_model->startSearch(m_filter->text().trimmed(), m_contents->isChecked());
        m_proxy->setQuickFilter({});
    });
    connect(m_contents, &QToolButton::toggled, this, [this](bool on) {
        m_filter->setPlaceholderText(on ? i18n("Texto que contienen los archivos (aquí y en subcarpetas)")
                                        : i18n("Filtrar por nombre (Intro busca en subcarpetas)"));
        if (isVirtual()) return;
        if (on && !m_recursive->isChecked()) m_recursive->setChecked(true);   // that starts the search
        else if (m_recursive->isChecked() && !m_filter->text().trimmed().isEmpty()) m_model->startSearch(m_filter->text().trimmed(), on);
    });
    connect(m_recursive, &QToolButton::toggled, this, [this](bool on) {
        if (isVirtual()) return;
        if (!on) m_contents->setChecked(false);   // contents always search the subfolders
        if (on && !m_filter->text().trimmed().isEmpty()) {
            m_proxy->setQuickFilter({});
            m_model->startSearch(m_filter->text().trimmed(), m_contents->isChecked());
        } else if (!on && m_model->searching()) {
            setPath(m_path, false);
            m_proxy->setQuickFilter(m_filter->text());
        }
    });

    connect(m_model, &FsModel::loadingChanged, this, [this](bool) {
        updateStatus();
        updateOverlay();
    });
    connect(m_model, &FsModel::errorOccurred, this, [this](const QString &msg) {
        emit status(msg);
        updateOverlay();
    });
    connect(m_model, &FsModel::searchProgress, this, [this](int n, bool done) {
        emit status(done ? i18n("%1 resultados").arg(n) : i18n("Buscando… %1 resultados").arg(n));
        updateOverlay();
    });
    connect(m_model, &FsModel::dropRequested, this, [this](const QList<QUrl> &urls, const QString &dest, Qt::DropAction) { handleDrop(urls, dest); });
    connect(m_model, &QAbstractItemModel::rowsInserted, this, [this] {
        if (!m_pendingSelect.isEmpty()) selectPaths(m_pendingSelect, m_pendingEdit);
        updateOverlay();
    });
    connect(m_model, &QAbstractItemModel::rowsRemoved, this, &Pane::updateOverlay);
    connect(m_selection, &QItemSelectionModel::selectionChanged, this, &Pane::updateStatus);
    connect(m_selection, &QItemSelectionModel::selectionChanged, this, &Pane::selectionChanged);
    connect(m_proxy, &QAbstractItemModel::layoutChanged, this, &Pane::updateStatus);
    connect(&Tags::get(), &Tags::changed, this, [this] {
        if (Tags::fromPlace(m_path) >= 0) refresh();
        else view()->viewport()->update();   // the dots
    });
    connect(&Starred::get(), &Starred::changed, this, [this] {
        if (m_path == Places::starred) refresh();
    });

    applySettings();
    setViewMode(Settings::get().viewMode);
}

void Pane::setupView(QAbstractItemView *v)
{
    v->setModel(m_proxy);
    v->setSelectionModel(m_selection);
    v->setSelectionMode(QAbstractItemView::ExtendedSelection);
    v->setEditTriggers(QAbstractItemView::EditKeyPressed);
    v->setDragEnabled(true);
    v->setAcceptDrops(true);
    // QListView::setMovement(Static) (icon view) switches drops off on the
    // viewport, which is what actually receives them: drags from the other
    // split pane were refused there.
    v->viewport()->setAcceptDrops(true);
    v->setDropIndicatorShown(true);
    v->setDragDropMode(QAbstractItemView::DragDrop);
    v->setDefaultDropAction(Qt::MoveAction);
    v->setContextMenuPolicy(Qt::CustomContextMenu);
    v->setMouseTracking(true);
    // Pixel steps: touchpads glide and SmoothScroll can animate the wheel.
    v->setVerticalScrollMode(QAbstractItemView::ScrollPerPixel);
    v->setHorizontalScrollMode(QAbstractItemView::ScrollPerPixel);
    v->installEventFilter(this);
    v->viewport()->installEventFilter(this);
    connect(v, &QWidget::customContextMenuRequested, this, [this, v](const QPoint &pos) {
        QModelIndex ix = v->indexAt(pos);
        if (qEnvironmentVariableIsSet("LUNA_DEBUG")) {
            const QPoint cur = v->viewport()->mapFromGlobal(QCursor::pos());
            qWarning("menu: view=%s pos=(%d,%d) cursor=(%d,%d) index=%s current=%s selected=%lld",
                     v->metaObject()->className(), pos.x(), pos.y(), cur.x(), cur.y(),
                     ix.isValid() ? qPrintable(ix.data().toString()) : "-",
                     m_selection->currentIndex().isValid() ? qPrintable(m_selection->currentIndex().data().toString()) : "-",
                     qlonglong(selectedItems().size()));
        }
        if (ix.isValid() && !m_selection->isSelected(ix)) m_selection->select(ix, QItemSelectionModel::ClearAndSelect | QItemSelectionModel::Rows);
        if (!ix.isValid()) m_selection->clearSelection();
        if (qEnvironmentVariableIsSet("LUNA_DEBUG"))
            qWarning("menu: after select: items=%lld paths=%lld", qlonglong(selectedItems().size()), qlonglong(selectedPaths().size()));
        contextMenu(v->viewport()->mapToGlobal(pos), ix.isValid());
    });
    // In the tree, clicking a folder opens it in place (expands/collapses)
    // instead of entering it; Enter still enters it.
    auto toggleInTree = [this](const QModelIndex &ix) {
        if (m_mode != ViewMode::Tree || !ix.isValid() || !ix.data(FsModel::IsDirRole).toBool()) return false;
        const QModelIndex row = ix.sibling(ix.row(), 0);
        m_tree->setExpanded(row, !m_tree->isExpanded(row));
        return true;
    };
    connect(v, &QAbstractItemView::doubleClicked, this, [this, toggleInTree](const QModelIndex &ix) {
        if (m_clickTimer) m_clickTimer->stop();   // it was a double click: no fileClicked
        // QTreeView emits doubleClicked and then activated for the same click
        if (!Settings::get().singleClick && toggleInTree(ix)) m_skipActivate = true;
    });
    connect(v, &QAbstractItemView::activated, this, [this](const QModelIndex &ix) {
        if (std::exchange(m_skipActivate, false)) return;
        if (!Settings::get().singleClick) activateIndex(ix);
    });
    connect(v, &QAbstractItemView::clicked, this, [this, toggleInTree](const QModelIndex &ix) {
        const bool plain = !(QApplication::keyboardModifiers() & (Qt::ControlModifier | Qt::ShiftModifier));
        if (Settings::get().singleClick) {
            if (plain && !toggleInTree(ix)) activateIndex(ix);
            return;
        }
        if (!plain || isVirtual()) return;
        // A plain click, reported once it is clear it was not the first half
        // of a double click (which opens the file).
        if (!m_clickTimer) {
            m_clickTimer = new QTimer(this);
            m_clickTimer->setSingleShot(true);
            connect(m_clickTimer, &QTimer::timeout, this, [this] { emit fileClicked(m_clickPath); });
        }
        m_clickPath = ix.data(FsModel::PathRole).toString();
        m_clickTimer->start(QApplication::doubleClickInterval());
    });
}

QAbstractItemView *Pane::view() const { return qobject_cast<QAbstractItemView *>(m_stack->currentWidget()); }

void Pane::focusView() { view()->setFocus(); }

QModelIndex Pane::sourceIndex(const QModelIndex &p) const { return m_proxy->mapToSource(p); }

QStringList Pane::pathsFor(const QModelIndexList &rows) const
{
    QStringList out;
    for (const QModelIndex &i : rows) out << m_model->filePath(sourceIndex(i));
    return out;
}

// One column-0 index per selected item. selectedRows() is not enough: the
// icon views select a single cell, not the whole six-column row.
QModelIndexList Pane::selectedItems() const
{
    // Straight from the selection ranges: selectedIndexes() would expand a
    // select-all into one index per cell, and persistent indexes are costly.
    QModelIndexList out;
    const QItemSelection selection = m_selection->selection();
    const bool overlap = selection.size() > 1;   // ranges may share rows
    QSet<std::pair<quintptr, int>> seen;        // (parent, row)
    for (const QItemSelectionRange &r : selection) {
        const QModelIndex parent = r.parent();
        const quintptr pid = parent.isValid() ? quintptr(parent.internalPointer()) + 1 : 0;
        for (int row = r.top(); row <= r.bottom(); ++row) {
            if (overlap) {
                if (seen.contains({pid, row})) continue;
                seen.insert({pid, row});
            }
            out << m_proxy->index(row, 0, parent);
        }
    }
    return out;
}

QStringList Pane::selectedPaths() const { return pathsFor(selectedItems()); }

bool Pane::isTrash() const { return m_path == FileOps::trashFiles(); }

bool Pane::isVirtual() const { return Places::isVirtual(m_path); }

bool Pane::isAdmin() const { return Admin::is(m_path); }

void Pane::openAsAdmin(const QString &dir) { setPath(Admin::toAdmin(dir.isEmpty() ? m_path : dir)); }

// What needs a real local path (terminal, git, archives, gpg, links, the
// trash, image edits) is not offered in root's folders; shortcuts land here.
bool Pane::notForAdmin()
{
    if (!isAdmin()) return false;
    emit status(i18n("Eso no está disponible en una carpeta de administrador."));
    return true;
}

// Root's files open as read-only copies in a private folder: the app sees
// the file, and nothing it saves can change the original by accident.
void Pane::openAdminCopies(const QStringList &paths, bool preview)
{
    if (paths.isEmpty()) return;
    emit status(paths.size() == 1 ? i18n("Copiando «%1» para abrirlo…").arg(Admin::fileName(paths[0]))
                                  : i18n("Copiando %1 archivos para abrirlos…").arg(paths.size()));
    QPointer<Pane> self(this);
    const QString noRoom = i18n("No hay sitio para la copia temporal.");
    QThreadPool::globalInstance()->start([self, paths, preview, noRoom] {
        QStringList copies, errors;
        const QString dir = Archive::privateDir();
        if (dir.isEmpty()) errors << noRoom;
        else
            for (const QString &p : paths) {
                const QString local = dir + '/' + Archive::memberFileName(Admin::fileName(p));
                if (!Admin::copy(p, local, {}, &errors)) continue;
                QFile::setPermissions(local, QFile::ReadOwner);
                copies << local;
            }
        QMetaObject::invokeMethod(qApp, [self, copies, errors, preview] {
            if (!self) return;
            if (!errors.isEmpty()) QMessageBox::warning(self, i18n("Abrir"), errors.join('\n'));
            if (copies.isEmpty()) {
                emit self->status({});
                return;
            }
            emit self->status(i18n("Abierto como copia de solo lectura: lo que cambies no llega a la carpeta de administrador."));
            if (preview) {
                (new Preview(copies[0], [](int) { return QString(); }, self->window()))->show();
                return;
            }
            const QStringList none = Apps::get().openDefault(copies);
            if (none.isEmpty()) return;
            OpenWithDialog d(none, self);
            if (d.exec() == QDialog::Accepted) Apps::get().launch(d.chosen(), none);
        }, Qt::QueuedConnection);
    });
}

// A change in root's folder, off the GUI thread: polkit may ask for the
// password again (it remembers it only a few minutes). op returns what it
// made (selected and renamed in place), or "" on failure.
void Pane::adminOp(std::function<QString(QString *error)> op, const QString &failText)
{
    QPointer<Pane> self(this);
    QThreadPool::globalInstance()->start([self, op, failText] {
        QString err;
        const QString made = op(&err);
        QMetaObject::invokeMethod(qApp, [self, made, err, failText] {
            if (!self) return;
            if (made.isEmpty()) {
                emit self->status(failText.arg(err));
                return;
            }
            self->m_pendingSelect = {made};
            self->m_pendingEdit = true;
            self->m_model->refresh();
        }, Qt::QueuedConnection);
    });
}

bool Pane::recursiveSearch() const { return m_recursive->isChecked() && !isVirtual(); }

// Restyle after a property the style sheet keys on changed. Only the frame
// and the title: repolishing the views would reset their own fonts.
void Pane::repolishFrame()
{
    for (QWidget *w : {static_cast<QWidget *>(this), m_title}) {
        w->style()->unpolish(w);
        w->style()->polish(w);
    }
    for (QLabel *l : m_title->findChildren<QLabel *>()) {
        l->style()->unpolish(l);
        l->style()->polish(l);
    }
    update();
}

// In the split view each pane is a tile, the active one framed in the
// accent (SkyTermX's focused panel).
void Pane::setActive(bool a)
{
    m_title->setProperty("active", a);
    setProperty("active", a);
    repolishFrame();
}

void Pane::applySettings()
{
    const Settings &s = Settings::get();
    updateTitle();   // its path is drawn in the theme's dim colour
    applyFrameMargins();
    applyGrouping();
    // Re-sorting a big folder is the expensive part: only when it matters
    // (zooming, for instance, also lands here).
    const QList<int> sortKey = {s.sortColumn, s.sortDescending, s.foldersFirst, s.showHidden};
    if (sortKey != m_sortKey) {
        m_sortKey = sortKey;
        m_proxy->sort(s.sortColumn, s.sortDescending ? Qt::DescendingOrder : Qt::AscendingOrder);
        for (QTreeView *t : {m_list, m_details, m_tree}) {
            t->header()->blockSignals(true);
            t->header()->setSortIndicator(s.sortColumn, s.sortDescending ? Qt::DescendingOrder : Qt::AscendingOrder);
            t->header()->blockSignals(false);
        }
        m_proxy->reapply();
    }
    applyIconSizes();
    for (QAbstractItemView *v : findChildren<QAbstractItemView *>()) v->viewport()->update();
    updateStatus();
}

// Narrow panes: hide the least useful columns so the name stays readable.
void Pane::adjustColumns(QTreeView *t)
{
    QList<int> optional;
    if (t == m_details) optional = {FsModel::Owner, FsModel::Permissions, FsModel::Type, FsModel::Modified, FsModel::Size};
    else optional = {FsModel::Modified, FsModel::Size};
    for (int c : optional) t->setColumnHidden(c, false);
    auto nameRoom = [&] {
        int used = 0;
        for (int c = 1; c < FsModel::ColumnCount; ++c)
            if (!t->isColumnHidden(c)) used += t->columnWidth(c);
        return t->viewport()->width() - used;
    };
    for (int c : optional) {
        if (nameRoom() >= 200) break;
        t->setColumnHidden(c, true);
    }
}

void Pane::applyIconSizes()
{
    const Settings &s = Settings::get();
    QFont vf = QApplication::font(m_icons);
    for (QAbstractItemView *v : {static_cast<QAbstractItemView *>(m_icons), static_cast<QAbstractItemView *>(m_compact),
                                 static_cast<QAbstractItemView *>(m_list), static_cast<QAbstractItemView *>(m_details),
                                 static_cast<QAbstractItemView *>(m_tree), static_cast<QAbstractItemView *>(m_columns)}) {
        QFont f = QApplication::font(v);   // each view class keeps the platform theme's font
        if (s.viewFontPt > 0) f.setPointSizeF(s.viewFontPt);
        if (v == m_icons) vf = f;
        if (v->font() != f) v->setFont(f);
    }
    const int is = Settings::iconSizeFor(s.iconZoom);
    m_icons->setIconSize(QSize(is, is));
    // The "Files" icon style draws tiles: a wider art box, two lines of name
    // and a line of details, with more air between them.
    const bool tiles = s.iconStyle == 2;
    const QSize art = Tiles::artSize(is);
    int gw = std::max(is + 60, 128), gh = is + QFontMetrics(vf).height() * 3 + 22;
    if (tiles) {
        gw = std::max(qRound(art.width() * 1.4) + 8, 152);   // room for "3,9 MB · 12/12/26"
        gh = IconDelegate::kArtTop + art.height() + IconDelegate::kArtGap + QFontMetrics(vf).height() * 2 + IconDelegate::kDetailGap
             + QFontMetrics(IconDelegate::detailFont(vf)).height() + 26;
    }
    m_icons->setGridSize(QSize(gw, gh));
    if (auto *d = dynamic_cast<IconDelegate *>(m_icons->itemDelegate())) {
        d->iconSize = is;
        d->grid = QSize(gw, gh);
        d->tiles = tiles;
        d->art = art;
    }
    const int ls = Settings::listIconSizeFor(s.listZoom);
    for (QAbstractItemView *v : {static_cast<QAbstractItemView *>(m_compact), static_cast<QAbstractItemView *>(m_list),
                                 static_cast<QAbstractItemView *>(m_details), static_cast<QAbstractItemView *>(m_tree),
                                 static_cast<QAbstractItemView *>(m_columns)})
        v->setIconSize(QSize(ls, ls));
    m_compact->setGridSize(QSize(260, ls + 8));
}

// Groups (Ajustes → Vista, or "Agrupar por") are for the icon view only:
// the lists keep their columns' order.
void Pane::applyGrouping()
{
    const int g = m_mode == ViewMode::Icons ? Settings::get().groupBy : 0;
    m_proxy->setGrouping(g);
    static_cast<GroupedIconView *>(m_icons)->setGrouped(g != 0);
}

void Pane::setViewMode(ViewMode m)
{
    m_mode = m;
    QWidget *w = nullptr;
    switch (m) {
    case ViewMode::Icons: w = m_icons; break;
    case ViewMode::Compact: w = m_compact; break;
    case ViewMode::List: w = m_list; break;
    case ViewMode::Details: w = m_details; break;
    case ViewMode::Tree: w = m_tree; break;
    case ViewMode::Columns: w = m_columns; break;
    }
    const bool hadFocus = view() && view()->hasFocus();
    applyGrouping();
    m_stack->setCurrentWidget(w);
    if (hadFocus) w->setFocus();
    QModelIndex cur = m_selection->currentIndex();
    if (cur.isValid()) view()->scrollTo(cur);
    emit historyChanged();   // lets the window refresh its view selector
}

void Pane::zoom(int delta)
{
    Settings &s = Settings::get();
    if (m_mode == ViewMode::Icons) s.iconZoom = std::clamp(s.iconZoom + delta, 0, 5);
    else s.listZoom = std::clamp(s.listZoom + delta, 0, 3);
    s.changed();
}

void Pane::setPath(const QString &path0, bool record, const QStringList &select)
{
    QString path = Places::isVirtual(path0) ? path0 : Admin::clean(path0);
    if (path.isEmpty()) return;
    QFileInfo fi(path);
    QStringList sel = select;
    if (!Places::isVirtual(path) && !Admin::is(path) && fi.exists() && !fi.isDir()) {   // a file: open its folder and select it
        sel = {path};
        path = fi.absolutePath();
    }
    if (record && !m_path.isEmpty() && path != m_path) {
        m_back << m_path;
        m_forward.clear();
    }
    closeFilter();
    m_path = path;
    updateTitle();
    m_trashBar->setVisible(isTrash());
    m_recursive->setVisible(!isVirtual() && !isAdmin());
    if (isVirtual()) m_model->setPaths(path, Places::contents(path));
    else m_model->setRoot(path);
    m_pendingSelect = sel;
    m_pendingEdit = false;
    m_columns->setRootIndex({});
    // Free space comes from statvfs, which can stall on a dead network mount.
    m_freeBytes = -1;
    QPointer<Pane> self(this);
    if (!isVirtual() && !isAdmin())
        QThreadPool::globalInstance()->start([self, path] {
            QStorageInfo si(path);
            const qint64 free = si.isValid() ? si.bytesAvailable() : -1;
            QMetaObject::invokeMethod(qApp, [self, path, free] {
                if (!self || self->m_path != path) return;
                self->m_freeBytes = free;
                self->updateStatus();
            }, Qt::QueuedConnection);
        });
    refreshGit();
    emit pathChanged(path);
    emit historyChanged();
    updateStatus();
}

// Inside a git repository: colour the names by their state and show the
// branch in the status bar. git runs in the background, at low priority,
// again a moment after the folder or the repository's index changes.
void Pane::refreshGit()
{
    static const bool haveGit = !QStandardPaths::findExecutable("git").isEmpty();
    QString root;
    if (haveGit && !isVirtual() && m_path.startsWith('/') && !m_path.startsWith("/run/user/"))
        for (QDir d(m_path);;) {
            if (QFileInfo::exists(d.filePath(".git"))) {
                root = d.absolutePath();
                break;
            }
            if (!d.cdUp()) break;
        }
    if (root != m_gitRoot) {
        m_gitRoot = root;
        if (m_gitWatch) {
            delete m_gitWatch;
            m_gitWatch = nullptr;
        }
        if (!root.isEmpty() && QFileInfo(root + "/.git").isDir()) {
            // git swaps index and HEAD in by renaming: a watch on the files
            // would die with the first change, the folder's does not
            m_gitWatch = new QFileSystemWatcher({root + "/.git"}, this);
            connect(m_gitWatch, &QFileSystemWatcher::directoryChanged, this, [this] {
                if (m_gitTimer && !m_gitRunning) m_gitTimer->start();
            });
        }
    }
    m_gitSummary.clear();
    m_proxy->setGitMarks({});
    if (root.isEmpty()) return;
    if (!m_gitTimer) {
        m_gitTimer = new QTimer(this);
        m_gitTimer->setSingleShot(true);
        m_gitTimer->setInterval(700);
        connect(m_gitTimer, &QTimer::timeout, this, &Pane::runGit);
        for (auto sig : {&QAbstractItemModel::rowsInserted, &QAbstractItemModel::rowsRemoved})
            connect(m_model, sig, this, [this] {
                if (!m_gitRoot.isEmpty() && !m_model->searching()) m_gitTimer->start();
            });
    }
    runGit();
}

void Pane::runGit()
{
    if (notForAdmin()) return;
    if (m_gitRoot.isEmpty()) return;
    if (m_gitRunning) {   // one at a time; a change during it asks for one more
        m_gitAgain = true;
        return;
    }
    m_gitRunning = true;
    auto *p = new QProcess(this);
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    env.insert("LC_ALL", "C");   // the branch line is parsed
    env.insert("GIT_OPTIONAL_LOCKS", "0");   // never compete with a git command the user runs
    env.insert("GIT_LITERAL_PATHSPECS", "1");
    p->setProcessEnvironment(env);
    const QString dir = m_path, root = m_gitRoot;
    connect(p, &QProcess::finished, this, [this, p, dir, root](int code) {
        p->deleteLater();
        m_gitRunning = false;
        if (std::exchange(m_gitAgain, false) || dir != m_path) {
            QTimer::singleShot(0, this, &Pane::runGit);
            if (dir != m_path) return;
        }
        if (code != 0) return;
        // Paths are relative to the repository; each one marks the item of
        // this folder it lives in (a folder shows its contents' state).
        const QString rel = QDir(root).relativeFilePath(dir);
        const QString prefix = rel == "." ? QString() : rel + '/';
        QHash<QString, char> marks;
        int changes = 0;
        QString branch;
        const QList<QByteArray> parts = p->readAllStandardOutput().split('\0');
        for (int i = 0; i < parts.size(); ++i) {
            const QString e = QString::fromUtf8(parts[i]);
            if (e.startsWith("## ")) {
                branch = e.mid(3);
                continue;
            }
            if (e.size() < 4) continue;
            const QString xy = e.left(2), path = e.mid(3);
            if (xy[0] == 'R' || xy[0] == 'C') ++i;   // -z puts the old name of a rename next
            ++changes;
            if (!path.startsWith(prefix)) continue;
            const QString item = path.mid(prefix.size()).section('/', 0, 0);
            const char state = xy.contains('U') || xy == "AA" || xy == "DD" ? 'c' : xy == "??" || xy[0] == 'A' ? 'n' : 'm';
            const char old = marks.value(item, 0);
            if (state == 'c' || (state == 'm' && old != 'c') || !old) marks[item] = state;
        }
        // "main...origin/main [ahead 1, behind 2]" → "main ↑1 ↓2"
        QString name = branch.section("...", 0, 0).section(' ', 0, 0);
        if (branch.startsWith("No commits yet on ")) name = branch.mid(18);
        if (branch.startsWith("HEAD (no branch)")) name = i18n("sin rama");
        static const QRegularExpression ahead("ahead (\\d+)"), behind("behind (\\d+)");
        if (auto m = ahead.match(branch); m.hasMatch()) name += QString::fromUtf8(" ↑") + m.captured(1);
        if (auto m = behind.match(branch); m.hasMatch()) name += QString::fromUtf8(" ↓") + m.captured(1);
        m_gitSummary = QString::fromUtf8("%1  ·  %2").arg(name, changes == 0 ? i18n("sin cambios")
                                                         : changes == 1 ? i18n("1 cambio")
                                                                        : i18n("%1 cambios").arg(changes));
        m_proxy->setGitMarks(marks);
        updateStatus();
    });
    p->start("nice", {"-n", "10", "git", "-C", dir, "status", "--porcelain=v1", "-z", "-b", "--untracked-files=normal", "--", "."});
}

void Pane::back()
{
    if (m_back.isEmpty()) return;
    const QString prev = m_path;
    m_forward << m_path;
    setPath(m_back.takeLast(), false, {prev});
}

void Pane::forward()
{
    if (m_forward.isEmpty()) return;
    m_back << m_path;
    setPath(m_forward.takeLast(), false);
}

void Pane::up()
{
    if (Admin::localPart(m_path) == "/") return;
    const QString cur = m_path;
    QString parent = isTrash() || isVirtual() ? QDir::homePath() : Admin::parent(m_path);
    setPath(parent, true, {cur});
}

void Pane::refresh()
{
    if (isVirtual()) {
        const QStringList keep = selectedPaths();
        m_model->setPaths(m_path, Places::contents(m_path));
        m_pendingSelect = keep;
        return;
    }
    m_model->refresh();
}

// "<b>Name</b>  /full/path", elided to the label's width: the path first
// (in the middle), then the name.
void Pane::updateTitle()
{
    const QString name = Places::displayName(m_path);
    const QString path = isVirtual() ? QString() : m_path;
    m_titleLabel->setToolTip(path);
    const int avail = m_titleLabel->contentsRect().width();
    QFont bold = m_titleLabel->font();
    bold.setBold(true);
    const QFontMetrics fb(bold), fm(m_titleLabel->font());
    const QString shownName = fb.elidedText(name, Qt::ElideRight, std::max(avail, 0));
    const int rest = avail - fb.horizontalAdvance(shownName) - 2 * fm.horizontalAdvance(' ');
    const QString shownPath = rest > fm.horizontalAdvance(i18n("/…/")) ? fm.elidedText(path, Qt::ElideMiddle, rest) : QString();
    m_titleLabel->setText(QString("<b>%1</b>&nbsp;&nbsp;<span style=\"color:%2\">%3</span>")
                              .arg(shownName.toHtmlEscaped(), Theme::get().fgDim.name(), shownPath.toHtmlEscaped()));
}

// The views would cover the frame's border: its width plus 2 px of air,
// which also keeps their square corners inside the rounded frame. A lone
// pane only has a frame as a card (Ajustes → Separación entre módulos).
void Pane::applyFrameMargins()
{
    const int m = property("split").toBool() ? 4 : Settings::get().moduleGap == 1 ? 3 : 0;
    layout()->setContentsMargins(m, m, m, m);
}

void Pane::setSplitMode(bool split)
{
    m_title->setVisible(split);
    setProperty("split", split);
    // the views would cover the tile's border: 2 px of border + 2 of air,
    // which also keeps their square corners inside the rounded frame
    applyFrameMargins();
    repolishFrame();
}

// ----------------------------------------------------------------- opening
void Pane::activateIndex(const QModelIndex &ix, bool newTab)
{
    if (!ix.isValid()) return;
    const QModelIndex s = sourceIndex(ix.sibling(ix.row(), 0));
    const FileEntry *e = m_model->entry(s);
    if (!e) return;
    const QString path = m_model->filePath(s);
    if (e->isDir) {
        if (m_mode == ViewMode::Columns && !newTab) return;   // columns browse in place
        if (newTab) emit openInNewTab(path);
        else setPath(path);
        return;
    }
    if (isTrash()) {
        emit propertiesRequested({path});
        return;
    }
    if (isAdmin()) {
        QStringList files;
        for (const QModelIndex &r : selectedItems())
            if (!r.data(FsModel::IsDirRole).toBool()) files << r.data(FsModel::PathRole).toString();
        openAdminCopies(files.contains(path) ? files : QStringList{path});
        return;
    }
    QStringList files;
    for (const QString &p : selectedPaths())
        if (!QFileInfo(p).isDir()) files << p;
    if (!files.contains(path)) files = {path};
    openFiles(files);
}

void Pane::setChooserFilter(const QStringList &globs, const QStringList &mimes, bool filesHidden)
{
    m_proxy->setChooserFilter(globs, mimes, filesHidden);
    updateStatus();
}

void Pane::openFiles(const QStringList &paths)
{
    if (m_chooser) {
        emit filesChosen(paths);
        return;
    }
    if (isAdmin()) {
        openAdminCopies(paths);
        return;
    }
    QStringList toOpen;
    QMimeDatabase db;
    for (const QString &p : paths) {
        QFileInfo fi(p);
        const QString mime = db.mimeTypeForFile(p).name();
        const bool exec = fi.isExecutable() && (mime == "application/x-executable" || mime == "application/x-pie-executable" ||
                                                 mime == "application/x-shellscript" || mime == "text/x-python3" ||
                                                 mime == "text/x-python" || mime == "application/x-sharedlib");
        if (!exec) {
            toOpen << p;
            continue;
        }
        int choice = Settings::get().executableText;   // 0 ask, 1 open, 2 run
        if (choice == 0) {
            QMessageBox box(this);
            box.setWindowTitle(i18n("Archivo ejecutable"));
            box.setText(i18n("«%1» es un programa. ¿Qué quieres hacer?").arg(fi.fileName()));
            auto *run = box.addButton(i18n("Ejecutar"), QMessageBox::AcceptRole);
            auto *term = box.addButton(i18n("Ejecutar en terminal"), QMessageBox::AcceptRole);
            auto *open = box.addButton(i18n("Abrir"), QMessageBox::AcceptRole);
            box.addButton(i18n("Cancelar"), QMessageBox::RejectRole);
            box.exec();
            if (box.clickedButton() == run) choice = 2;
            else if (box.clickedButton() == open) choice = 1;
            else if (box.clickedButton() == term) {
                QStringList cmd = QProcess::splitCommand(Settings::get().terminal);
                if (cmd.isEmpty()) cmd = {"xdg-terminal-exec"};
                QString prog = cmd.takeFirst();
                cmd << p;
                QProcess::startDetached(prog, cmd, fi.absolutePath());
                continue;
            } else continue;
        }
        if (choice == 2) QProcess::startDetached(p, {}, fi.absolutePath());
        else toOpen << p;
    }
    if (toOpen.isEmpty()) return;
    Recent::add(toOpen);
    QStringList none = Apps::get().openDefault(toOpen);
    if (!isVirtual() && Crypto::haveGpg())
        for (const QString &p : QStringList(none))
            if (Crypto::isEncrypted(p)) {
                none.removeAll(p);
                Crypto::decryptDialog(this, p, QFileInfo(p).absolutePath(), [this](bool ok, const QString &msg, const QString &made) {
                    if (!ok) QMessageBox::warning(this, i18n("Descifrar"), msg);
                    emit status(msg);
                    if (ok) {
                        m_pendingSelect = {made};
                        m_model->refresh();
                    }
                });
            }
    if (!none.isEmpty()) {
        OpenWithDialog d(none, this);
        if (d.exec() == QDialog::Accepted) {
            if (d.makeDefault()) Apps::get().setDefault(db.mimeTypeForFile(none[0]).name(), d.chosen());
            Apps::get().launch(d.chosen(), none);
        }
    }
}

void Pane::openSelection(bool newTab)
{
    QModelIndexList rows = selectedItems();
    QStringList files;
    for (const QModelIndex &ix : rows) {
        QModelIndex s = sourceIndex(ix);
        const FileEntry *e = m_model->entry(s);
        if (!e) continue;
        if (e->isDir) {
            if (newTab || rows.size() > 1) emit openInNewTab(m_model->filePath(s));
            else setPath(m_model->filePath(s));
        } else {
            files << m_model->filePath(s);
        }
    }
    if (!files.isEmpty()) openFiles(files);
}

void Pane::openWithDialog()
{
    QStringList paths = selectedPaths();
    if (paths.isEmpty() || notForAdmin()) return;
    OpenWithDialog d(paths, this);
    if (d.exec() != QDialog::Accepted) return;
    if (d.makeDefault()) Apps::get().setDefault(QMimeDatabase().mimeTypeForFile(paths[0]).name(), d.chosen());
    Recent::add(paths);
    Apps::get().launch(d.chosen(), paths);
}

// The user's own apps, when installed: Sonata plays folders (single instance,
// so a running Sonata just gets them), julss.disk shows what fills one.
static bool haveSonata() { return !QStandardPaths::findExecutable("sonata").isEmpty(); }

static bool haveDiskPanel()
{
    static const bool yes = QFileInfo::exists(QDir::homePath() + "/.config/omarchy/plugins/julss.disk") &&
                            !QStandardPaths::findExecutable("omarchy-shell").isEmpty();
    return yes;
}

static void playInSonata(const QStringList &paths)
{
    QStringList args{"--play"};
    args += paths;
    if (!QStandardPaths::findExecutable("uwsm-app").isEmpty()) QProcess::startDetached("uwsm-app", QStringList{"--", "sonata"} + args);
    else QProcess::startDetached("sonata", args);
}

static void showDiskUsage(const QString &path)
{
    const QByteArray json = QJsonDocument(QJsonObject{{"view", "treemap"}, {"path", path}}).toJson(QJsonDocument::Compact);
    QProcess::startDetached("omarchy-shell", {"shell", "summon", "julss.disk", QString::fromUtf8(json)});
}

// "name (1920 px).jpg", "name (2).png"…: never overwrite anything.
static QString freeName(const QString &dir, const QString &base, const QString &suffix, const QString &ext)
{
    QString name = base + suffix + '.' + ext;
    for (int n = 2; QFileInfo::exists(dir + '/' + name); ++n) name = base + suffix + QString(" (%1)").arg(n) + '.' + ext;
    return dir + '/' + name;
}

// Quick picture edits with ImageMagick. Rotating changes the photo (after
// applying its EXIF orientation); resizing and converting write new files
// next to it. One magick at a time, at low priority.
QMenu *Pane::imageMenu(const QStringList &paths, QWidget *parent)
{
    static const bool magick = !QStandardPaths::findExecutable("magick").isEmpty();
    if (!magick || paths.isEmpty() || isVirtual()) return nullptr;
    QMimeDatabase db;
    for (const QString &p : paths) {
        const QString mime = db.mimeTypeForFile(p).name();
        if (!mime.startsWith("image/") || mime == "image/svg+xml") return nullptr;
    }
    auto *m = new QMenu(i18n("Imagen"), parent);
    m->setIcon(Icons::get().ui("image"));
    const int n = int(paths.size());
    const QString many = n == 1 ? QString() : QString::fromUtf8(" (%1)").arg(n);

    // runs the commands one after the other, then reports in the status bar
    auto run = [this](QList<QStringList> jobs, const QString &done) {
        auto queue = std::make_shared<QList<QStringList>>(std::move(jobs));
        auto failed = std::make_shared<int>(0);
        auto step = std::make_shared<std::function<void()>>();
        std::weak_ptr<std::function<void()>> weak = step;   // only the running process keeps it alive
        QPointer<Pane> self(this);
        *step = [queue, failed, weak, self, done] {
            if (queue->isEmpty()) {
                if (self) emit self->status(*failed ? i18n("%1 (%2 con errores)").arg(done).arg(*failed) : done);
                return;
            }
            auto *p = new QProcess;
            QObject::connect(p, &QProcess::finished, p, [p, failed, keep = weak.lock()](int code, QProcess::ExitStatus st) {
                if (code != 0 || st != QProcess::NormalExit) ++*failed;
                p->deleteLater();
                (*keep)();
            });
            p->start("nice", QStringList{"-n", "10", "magick"} + queue->takeFirst());
        };
        (*step)();
    };

    auto rotate = [paths, run, n](int degrees) {
        QList<QStringList> jobs;
        for (const QString &p : paths) jobs << QStringList{"mogrify", "-auto-orient", "-rotate", QString::number(degrees), p};
        run(jobs, n == 1 ? i18n("Imagen girada") : i18n("%1 imágenes giradas").arg(n));
    };
    m->addAction(i18n("Girar a la derecha") + many, this, [rotate] { rotate(90); });
    m->addAction(i18n("Girar a la izquierda") + many, this, [rotate] { rotate(-90); });
    m->addSeparator();

    auto *sizes = m->addMenu(i18n("Reducir tamaño (copia)"));
    struct Size { const char *label, *geometry, *suffix; };
    for (const Size &s : {Size{I18N_NOOP("Máximo 3840 px (4K)"), "3840x3840>", " (3840 px)"}, Size{I18N_NOOP("Máximo 1920 px"), "1920x1920>", " (1920 px)"},
                          Size{I18N_NOOP("Máximo 1280 px"), "1280x1280>", " (1280 px)"}, Size{I18N_NOOP("La mitad (50 %)"), "50%", " (50 %)"}}) {
        sizes->addAction(i18n(s.label), this, [paths, run, s, n] {
            QList<QStringList> jobs;
            for (const QString &p : paths) {
                const QFileInfo fi(p);
                jobs << QStringList{p, "-auto-orient", "-resize", QString::fromUtf8(s.geometry),
                                    freeName(fi.absolutePath(), fi.completeBaseName(), QString::fromUtf8(s.suffix), fi.suffix())};
            }
            run(jobs, n == 1 ? i18n("Copia reducida creada") : i18n("%1 copias reducidas creadas").arg(n));
        });
    }
    auto *formats = m->addMenu(i18n("Convertir a (copia)"));
    for (const char *ext : {"jpg", "png", "webp"}) {
        formats->addAction(QString(ext).toUpper(), this, [paths, run, ext, n] {
            QList<QStringList> jobs;
            for (const QString &p : paths) {
                const QFileInfo fi(p);
                if (fi.suffix().compare(ext, Qt::CaseInsensitive) == 0) continue;   // already that format
                QStringList args{p, "-auto-orient"};
                if (QString(ext) == "jpg") args << "-quality" << "92";
                jobs << (args << freeName(fi.absolutePath(), fi.completeBaseName(), QString(), ext));
            }
            run(jobs, n == 1 ? i18n("Imagen convertida a %1").arg(QString(ext).toUpper())
                             : i18n("%1 imágenes convertidas a %2").arg(n).arg(QString(ext).toUpper()));
        });
    }
    return m;
}

// The other Omarchy workspaces, read from hyprctl when the submenu opens; the
// file opens there with its default app while you stay where you are.
QMenu *Pane::workspaceMenu(const QStringList &paths, QWidget *parent)
{
    auto *m = new QMenu(i18n("Abrir en el escritorio"), parent);
    m->setIcon(Icons::get().ui("split"));
    connect(m, &QMenu::aboutToShow, m, [m, paths] {
        m->clear();
        auto json = [](const QString &what) {
            QProcess p;
            p.start("hyprctl", {"-j", what});
            p.waitForFinished(1000);
            return QJsonDocument::fromJson(p.readAllStandardOutput());
        };
        const int active = json("activeworkspace").object().value("id").toInt();
        QMap<int, int> windows;   // id → windows, sorted
        for (const QJsonValue &v : json("workspaces").array())
            if (const int id = v.toObject().value("id").toInt(); id > 0) windows[id] = v.toObject().value("windows").toInt();
        auto add = [m, paths](int id, const QString &label) {
            m->addAction(label, m, [paths, id] { Apps::get().openDefault(paths, id); });
        };
        for (auto it = windows.cbegin(); it != windows.cend(); ++it) {
            if (it.key() == active) continue;
            const int n = it.value();
            add(it.key(), i18n("Escritorio %1  ·  %2").arg(it.key()).arg(n == 1 ? i18n("1 ventana") : i18n("%1 ventanas").arg(n)));
        }
        int next = 1;
        while (windows.contains(next) || next == active) ++next;
        if (!m->isEmpty()) m->addSeparator();
        add(next, i18n("Escritorio nuevo (%1)").arg(next));
    });
    return m;
}

QMenu *Pane::openWithMenu(const QStringList &paths, QWidget *parent)
{
    auto *m = new QMenu(i18n("Abrir con"), parent);
    m->setIcon(Icons::get().ui("open"));
    const QString mime = QMimeDatabase().mimeTypeForFile(paths.value(0)).name();
    const QString def = Apps::get().defaultFor(mime);
    for (const AppInfo *a : Apps::get().forMime(mime)) {
        QString label = a->name + (a->id == def ? i18n("  (predeterminada)") : QString());
        const QString id = a->id;
        m->addAction(Icons::get().app(a->icon), label, this, [paths, id] {
            Recent::add(paths);
            Apps::get().launch(id, paths);
        });
    }
    if (!m->isEmpty()) m->addSeparator();
    m->addAction(i18n("Otra aplicación…"), this, &Pane::openWithDialog);
    return m;
}

// ------------------------------------------------- "Mover a" / "Copiar a"
QMenu *Pane::transferMenu(bool move, QWidget *parent)
{
    auto *m = new QMenu(move ? i18n("Mover a") : i18n("Copiar a"), parent);
    m->setIcon(Icons::get().ui(move ? "cut" : "copy"));
    const QStringList sel = selectedPaths();
    QSet<QString> used;
    auto add = [&](const QIcon &icon, const QString &label, const QString &dest) {
        if (dest.isEmpty() || used.contains(dest) || dest == m_path || !QFileInfo(dest).isDir()) return;
        for (const QString &s : sel)
            if (dest == s || dest.startsWith(s + '/')) return;   // never into itself
        used.insert(dest);
        m->addAction(icon, label, this, [this, move, dest] { transferSelection(move, dest); })->setToolTip(dest);
    };
    if (m_other && m_other->path() != m_path) {
        add(Icons::get().ui("split"), i18n("Otro panel: %1").arg(QFileInfo(m_other->path()).fileName()), m_other->path());
        m->addSeparator();
    }
    // Recent destinations
    const QStringList recent = QSettings("luna", "luna").value("transfer/recent").toStringList();
    int before = m->actions().size();
    for (const QString &r : recent.mid(0, 5)) add(Icons::get().forFolder(r), QFileInfo(r).fileName(), r);
    if (m->actions().size() > before) m->addSeparator();
    // Places
    const QString home = QDir::homePath();
    add(Icons::get().place("home"), i18n("Carpeta personal"), home);
    struct P { QStandardPaths::StandardLocation l; const char *name; };
    for (P p : {P{QStandardPaths::DocumentsLocation, I18N_NOOP("Documentos")}, P{QStandardPaths::DownloadLocation, I18N_NOOP("Descargas")},
                P{QStandardPaths::MusicLocation, I18N_NOOP("Música")}, P{QStandardPaths::PicturesLocation, I18N_NOOP("Imágenes")},
                P{QStandardPaths::MoviesLocation, I18N_NOOP("Vídeos")}, P{QStandardPaths::DesktopLocation, I18N_NOOP("Escritorio")}}) {
        const QString d = QStandardPaths::writableLocation(p.l);
        if (d != home) add(Icons::get().forFolder(d), i18n(p.name), d);
    }
    // GTK bookmarks (local ones)
    QFile f(QDir::homePath() + "/.config/gtk-3.0/bookmarks");
    if (f.open(QIODevice::ReadOnly)) {
        before = m->actions().size();
        while (!f.atEnd()) {
            const QString line = QString::fromUtf8(f.readLine()).trimmed();
            if (!line.startsWith("file://")) continue;
            const int sp = line.indexOf(' ');
            const QString path = QUrl(sp < 0 ? line : line.left(sp)).toLocalFile();
            const QString label = sp < 0 ? QFileInfo(path).fileName() : line.mid(sp + 1);
            if (m->actions().size() == before) m->addSeparator();
            add(Icons::get().forFolder(path), label, path);
        }
    }
    m->addSeparator();
    m->addAction(Icons::get().ui("open"), i18n("Elegir carpeta…"), this, [this, move] { transferSelection(move); });
    return m;
}

void Pane::transferSelection(bool move, const QString &dest0)
{
    const QStringList sel = selectedPaths();
    if (sel.isEmpty()) return;
    QString dest = dest0;
    if (dest.isEmpty()) {
        QFileDialog dlg(this, move ? i18n("Mover %1 elemento(s) a…").arg(sel.size()) : i18n("Copiar %1 elemento(s) a…").arg(sel.size()),
                        isAdmin() ? QDir::homePath() : m_path);
        dlg.setFileMode(QFileDialog::Directory);
        dlg.setOptions(QFileDialog::ShowDirsOnly | QFileDialog::DontUseNativeDialog);
        dlg.setLabelText(QFileDialog::Accept, move ? i18n("Mover aquí") : i18n("Copiar aquí"));
        dlg.setLabelText(QFileDialog::Reject, i18n("Cancelar"));
        dlg.setLabelText(QFileDialog::LookIn, i18n("Buscar en:"));
        dlg.setLabelText(QFileDialog::FileName, i18n("Carpeta:"));
        dlg.setSidebarUrls({QUrl::fromLocalFile(QDir::homePath()), QUrl::fromLocalFile(QStandardPaths::writableLocation(QStandardPaths::DocumentsLocation)),
                            QUrl::fromLocalFile(QStandardPaths::writableLocation(QStandardPaths::DownloadLocation)),
                            QUrl::fromLocalFile(QStandardPaths::writableLocation(QStandardPaths::PicturesLocation))});
        if (dlg.exec() != QDialog::Accepted || dlg.selectedFiles().isEmpty()) return;
        dest = dlg.selectedFiles().first();
    }
    for (const QString &s : sel)
        if (dest == s || dest.startsWith(s + '/')) {
            QMessageBox::warning(this, move ? i18n("Mover") : i18n("Copiar"), i18n("No se puede meter «%1» dentro de sí misma.").arg(QFileInfo(s).fileName()));
            return;
        }
    QSettings q("luna", "luna");
    QStringList recent = q.value("transfer/recent").toStringList();
    recent.removeAll(dest);
    recent.prepend(dest);
    q.setValue("transfer/recent", recent.mid(0, 8));
    if (move) FileOps::get().move(sel, dest);
    else FileOps::get().copy(sel, dest);
    emit status(i18n("%1 %2 elemento(s) a %3").arg(move ? i18n("Moviendo") : i18n("Copiando")).arg(sel.size()).arg(QFileInfo(dest).fileName()));
}

// ------------------------------------------------------------------ actions
void Pane::selectPaths(const QStringList &paths, bool edit)
{
    QItemSelection sel;
    QModelIndex first;
    QStringList missing;
    for (const QString &p : paths) {
        QModelIndex s = m_model->indexForPath(p);
        if (!s.isValid()) {
            missing << p;
            continue;
        }
        QModelIndex px = m_proxy->mapFromSource(s);
        if (!px.isValid()) continue;
        sel.select(px, px.sibling(px.row(), FsModel::ColumnCount - 1));
        if (!first.isValid()) first = px;
    }
    m_pendingSelect = missing;
    if (missing.isEmpty()) m_pendingEdit = false;
    if (!first.isValid()) return;
    m_selection->select(sel, QItemSelectionModel::ClearAndSelect | QItemSelectionModel::Rows);
    m_selection->setCurrentIndex(first, QItemSelectionModel::NoUpdate);
    view()->scrollTo(first);
    if (edit && missing.isEmpty()) {
        view()->setFocus();
        view()->edit(first);
    }
}

void Pane::renameSelected()
{
    QModelIndexList rows = selectedItems();
    if (rows.isEmpty() || isTrash()) return;
    if (rows.size() > 1 && notForAdmin()) return;
    if (rows.size() == 1) {
        m_selection->setCurrentIndex(rows[0], QItemSelectionModel::NoUpdate);
        view()->edit(rows[0]);
        return;
    }
    // Batch rename: find/replace, a template with a counter, added text or case
    RenameDialog d(selectedPaths(), this);
    if (d.exec() != QDialog::Accepted) return;
    const Undo::Pairs renamed = d.renamed();
    Undo::get().record(Undo::Rename, renamed);
    if (!d.errors().isEmpty()) QMessageBox::warning(this, i18n("Renombrar"), i18n("No se pudieron renombrar:\n") + d.errors().join('\n'));
    QStringList now;
    for (const auto &r : renamed) now << r.second;
    m_pendingSelect = now;   // keep them selected under their new names
    m_model->refresh();
}

void Pane::newFolder()
{
    if (isTrash() || m_model->searching()) return;
    if (isAdmin()) {
        const QString dir = m_path, base = i18n("Nueva carpeta");
        adminOp([dir, base](QString *err) {
            const QString p = dir + '/' + FileOps::uniqueName(dir, base);
            return Admin::makeDir(p, err) ? p : QString();
        }, i18n("No se pudo crear la carpeta: %1"));
        return;
    }
    const QString name = FileOps::uniqueName(m_path, i18n("Nueva carpeta"));
    if (!QDir(m_path).mkdir(name)) {
        emit status(i18n("No se pudo crear la carpeta (¿sin permisos?)."));
        return;
    }
    m_pendingSelect = {m_path + '/' + name};
    m_pendingEdit = true;
    Undo::get().record(Undo::Create, {{QString(), m_path + '/' + name}}, true);
    m_model->refresh();
}

void Pane::newFile()
{
    if (isTrash() || m_model->searching()) return;
    if (isAdmin()) {
        const QString dir = m_path, base = i18n("Archivo nuevo.txt");
        adminOp([dir, base](QString *err) {
            const QString p = dir + '/' + FileOps::uniqueName(dir, base);
            return Admin::makeFile(p, err) ? p : QString();
        }, i18n("No se pudo crear el archivo: %1"));
        return;
    }
    const QString name = FileOps::uniqueName(m_path, i18n("Archivo nuevo.txt"));
    QFile f(m_path + '/' + name);
    if (!f.open(QIODevice::WriteOnly)) {
        emit status(i18n("No se pudo crear el archivo (¿sin permisos?)."));
        return;
    }
    f.close();
    m_pendingSelect = {f.fileName()};
    m_pendingEdit = true;
    Undo::get().record(Undo::Create, {{QString(), f.fileName()}});
    m_model->refresh();
}

void Pane::copySelection()
{
    QStringList p = selectedPaths();
    if (p.isEmpty()) return;
    FileOps::toClipboard(p, false);
    emit status(i18n("%1 elemento(s) copiados al portapapeles").arg(p.size()));
}

void Pane::cutSelection()
{
    QStringList p = selectedPaths();
    if (p.isEmpty() || isTrash()) return;
    FileOps::toClipboard(p, true);
    emit status(i18n("%1 elemento(s) cortados").arg(p.size()));
}

void Pane::paste()
{
    if (isTrash() || isVirtual()) return;
    bool cut = false;
    QStringList srcs = FileOps::fromClipboard(&cut);
    if (srcs.isEmpty()) return;
    const QString dest = m_path;
    Job *j = cut ? FileOps::get().move(srcs, dest) : FileOps::get().copy(srcs, dest);
    QPointer<Pane> self(this);
    connect(j, &Job::finished, this, [self, j](const QStringList &) {
        if (self) self->m_pendingSelect = j->createdPaths();
    });
    if (cut) QApplication::clipboard()->clear();
}

void Pane::trashSelection()
{
    QStringList p = selectedPaths();
    if (p.isEmpty()) return;
    if (isTrash() || isAdmin()) {   // root's files have no trash
        deleteSelection();
        return;
    }
    if (Settings::get().confirmTrash &&
        QMessageBox::question(this, i18n("Papelera"), i18n("¿Mover %1 elemento(s) a la papelera?").arg(p.size())) != QMessageBox::Yes)
        return;
    QStringList errors = FileOps::get().trash(p);
    if (!errors.isEmpty()) {
        if (QMessageBox::question(this, i18n("Papelera"), errors.join('\n') + i18n("\n\n¿Eliminarlos definitivamente?")) == QMessageBox::Yes)
            deleteSelection();
    } else {
        emit status(i18n("%1 elemento(s) movidos a la papelera").arg(p.size()));
    }
    m_model->refresh();
}

void Pane::deleteSelection()
{
    QStringList p = selectedPaths();
    if (p.isEmpty()) return;
    if ((Settings::get().confirmDelete || isAdmin()) &&
        QMessageBox::warning(this, i18n("Eliminar definitivamente"),
                             p.size() == 1 ? i18n("¿Eliminar definitivamente «%1»? No se puede deshacer.").arg(Admin::fileName(p[0]))
                                           : i18n("¿Eliminar definitivamente %1 elementos? No se puede deshacer.").arg(p.size()),
                             QMessageBox::Yes | QMessageBox::No, QMessageBox::No) != QMessageBox::Yes)
        return;
    FileOps::get().deleteForever(p);
    if (isTrash())
        for (const QString &x : p) QFile::remove(FileOps::infoFile(x));
}

void Pane::restoreSelection()
{
    QStringList p = selectedPaths();
    if (!p.isEmpty() && isTrash()) FileOps::get().restore(p);
}

void Pane::selectAll() { view()->selectAll(); }

void Pane::invertSelection()
{
    QItemSelection all(m_proxy->index(0, 0), m_proxy->index(m_proxy->rowCount() - 1, FsModel::ColumnCount - 1));
    m_selection->select(all, QItemSelectionModel::Toggle | QItemSelectionModel::Rows);
}

void Pane::showPreview()
{
    QAbstractItemView *v = view();
    QModelIndex cur = v->currentIndex();
    if (!cur.isValid() || !m_selection->isSelected(cur)) {
        const QModelIndexList sel = selectedItems();
        if (sel.isEmpty()) return;
        cur = sel.first();
    }
    const QString path = cur.sibling(cur.row(), 0).data(FsModel::PathRole).toString();
    if (path.isEmpty() || Preview::isOpen()) return;
    if (isAdmin()) {   // a read-only copy, one file at a time
        if (cur.sibling(cur.row(), 0).data(FsModel::IsDirRole).toBool()) return;
        openAdminCopies({path}, true);
        return;
    }
    // ←/→ in the preview walk the view: the selection follows, like Nautilus
    auto step = [this, v](int delta) -> QString {
        const QModelIndex at = v->currentIndex().sibling(v->currentIndex().row(), 0);
        QModelIndex next;
        if (auto *t = qobject_cast<QTreeView *>(v)) next = delta > 0 ? t->indexBelow(at) : t->indexAbove(at);
        else next = at.sibling(at.row() + delta, 0);
        if (!next.isValid()) return {};
        m_selection->setCurrentIndex(next, QItemSelectionModel::ClearAndSelect | QItemSelectionModel::Rows);
        v->scrollTo(next);
        return next.data(FsModel::PathRole).toString();
    };
    auto *p = new Preview(path, step, window());
    p->show();
}

void Pane::openTerminal()
{
    if (notForAdmin()) return;
    QString dir = m_path;
    QStringList sel = selectedPaths();
    if (sel.size() == 1 && QFileInfo(sel[0]).isDir()) dir = sel[0];
    else if (isVirtual()) dir = sel.isEmpty() ? QDir::homePath() : QFileInfo(sel[0]).absolutePath();
    Apps::get().runTerminal(dir);
}

void Pane::copyPath()
{
    QStringList p = selectedPaths();
    if (p.isEmpty()) p = {m_path};
    for (QString &x : p) x = Admin::localPart(x);
    QApplication::clipboard()->setText(p.join('\n'));
    emit status(i18n("Ruta copiada"));
}

void Pane::createLink()
{
    if (notForAdmin()) return;
    QStringList p = selectedPaths();
    if (!p.isEmpty() && !isVirtual()) FileOps::get().link(p, m_path);
}

void Pane::compressSelection()
{
    if (notForAdmin()) return;
    QStringList p = selectedPaths();
    if (p.isEmpty() || isVirtual()) return;
    QString base = p.size() == 1 ? QFileInfo(p[0]).completeBaseName() : QFileInfo(m_path).fileName();
    if (base.isEmpty()) base = i18n("archivo");
    QStringList formats = {".zip", ".tar.gz", ".tar.xz", ".tar.zst", ".7z"};
    bool ok;
    QString fmt = QInputDialog::getItem(this, i18n("Comprimir"), i18n("Formato de «%1»:").arg(base), formats, 0, false, &ok);
    if (!ok) return;
    const QString out = m_path + '/' + FileOps::uniqueName(m_path, base + fmt);
    // search results come from several folders: names relative to the folder they share
    auto under = [](const QString &x, const QString &dir) {
        const QString r = QDir(dir).relativeFilePath(x);
        return r != "." && r != ".." && !r.startsWith("../");
    };
    QString common = QFileInfo(p[0]).absolutePath();
    for (const QString &x : p)
        while (!under(x, common)) {
            const QString up = QFileInfo(common).absolutePath();
            if (up == common) break;   // "/"
            common = up;
        }
    QStringList rel;
    for (const QString &x : p) rel << QDir(common).relativeFilePath(x);
    auto *proc = new QProcess(this);
    proc->setWorkingDirectory(common);
    watchMissingProgram(proc);
    connect(proc, &QProcess::finished, this, [this, proc, out](int code) {
        proc->deleteLater();
        emit status(code == 0 ? i18n("Creado «%1»").arg(QFileInfo(out).fileName()) : i18n("Error al comprimir"));
        if (code == 0) {
            m_pendingSelect = {out};
            m_model->refresh();
        }
    });
    emit status(i18n("Comprimiendo…"));
    if (fmt == ".7z") proc->start("7z", QStringList{"a", out, "--"} + rel);
    else proc->start("bsdtar", QStringList{"-a", "-cf", out, "--"} + rel);
}

// A program that is not installed never ends: say so instead of a "…" that stays.
void Pane::watchMissingProgram(QProcess *proc, const QString &emptyDir)
{
    connect(proc, &QProcess::errorOccurred, this, [this, proc, emptyDir](QProcess::ProcessError e) {
        if (e != QProcess::FailedToStart) return;
        emit status(i18n("Falta el programa «%1»: instálalo para usar esto.").arg(proc->program()));
        if (!emptyDir.isEmpty()) QDir().rmdir(emptyDir);
        proc->deleteLater();
    });
}

void Pane::extractSelection()
{
    if (notForAdmin()) return;
    if (isVirtual()) return;
    for (const QString &p : selectedPaths()) {
        QFileInfo fi(p);
        QString base = fi.fileName();
        for (const QString &ext : {".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz", ".zip", ".7z", ".rar", ".tar"})
            if (base.endsWith(ext, Qt::CaseInsensitive)) {
                base.chop(ext.size());
                break;
            }
        const QString dir = m_path + '/' + FileOps::uniqueName(m_path, base);
        QDir().mkpath(dir);
        auto *proc = new QProcess(this);
        watchMissingProgram(proc, dir);
        connect(proc, &QProcess::finished, this, [this, proc, dir](int code) {
            proc->deleteLater();
            emit status(code == 0 ? i18n("Extraído en «%1»").arg(QFileInfo(dir).fileName()) : i18n("Error al extraer"));
            m_pendingSelect = {dir};
            m_model->refresh();
        });
        emit status(i18n("Extrayendo…"));
        if (p.endsWith(".7z", Qt::CaseInsensitive) || p.endsWith(".rar", Qt::CaseInsensitive)) proc->start("7z", {"x", "-o" + dir, p});
        else proc->start("bsdtar", {"-xf", p, "-C", dir});
    }
}

void Pane::encryptSelection()
{
    if (notForAdmin()) return;
    const QStringList sel = selectedPaths();
    if (sel.isEmpty() || isVirtual()) return;
    Crypto::encryptDialog(this, sel, m_path, [this](bool ok, const QString &msg, const QString &made) {
        if (!ok) QMessageBox::warning(this, i18n("Comprimir y cifrar"), msg);
        emit status(msg);
        if (ok) {
            m_pendingSelect = {made};
            m_model->refresh();
        }
    });
    emit status(i18n("Cifrando…"));
}

void Pane::decryptSelection()
{
    if (notForAdmin()) return;
    if (isVirtual()) return;
    for (const QString &p : selectedPaths()) {
        if (!Crypto::isEncrypted(p)) continue;
        Crypto::decryptDialog(this, p, m_path, [this](bool ok, const QString &msg, const QString &made) {
            if (!ok) QMessageBox::warning(this, i18n("Descifrar"), msg);
            emit status(msg);
            if (ok) {
                m_pendingSelect = {made};
                m_model->refresh();
            }
        });
    }
}

void Pane::handleDrop(const QList<QUrl> &urls, const QString &dest)
{
    QStringList srcs;
    bool admin = Admin::is(dest);
    for (const QUrl &u : urls)
        if (const QString p = Admin::fromUrl(u); !p.isEmpty()) {
            srcs << p;
            admin |= Admin::is(p);
        }
    if (srcs.isEmpty() || isVirtual()) return;
    if (admin) {   // into or out of root's folders: copy, or move with Shift
        if (dest.startsWith(FileOps::trashFiles())) return;
        if (QApplication::keyboardModifiers() & Qt::ShiftModifier) FileOps::get().move(srcs, dest);
        else FileOps::get().copy(srcs, dest);
        return;
    }
    if (dest.startsWith(FileOps::trashFiles())) {
        if (!srcs.isEmpty() && dest.startsWith(FileOps::trashFiles())) {
            FileOps::get().trash(srcs);
            m_model->refresh();
        }
        return;
    }
    const auto mods = QApplication::keyboardModifiers();
    if ((mods & Qt::ControlModifier) && (mods & Qt::ShiftModifier)) FileOps::get().link(srcs, dest);
    else if (mods & Qt::ControlModifier) FileOps::get().copy(srcs, dest);
    else if (mods & Qt::ShiftModifier) FileOps::get().move(srcs, dest);
    else if (FileOps::sameDevice(srcs[0], dest)) FileOps::get().move(srcs, dest);
    else FileOps::get().copy(srcs, dest);
}

// --------------------------------------------------------------- filtering
void Pane::showFilter(const QString &initial)
{
    m_filterBar->show();
    m_filter->setFocus();
    if (!initial.isEmpty()) m_filter->setText(m_filter->text() + initial);
}

void Pane::applyLimits()
{
    m_proxy->setLimits(m_dateLimit, m_sizeLimit);
    static const char *dates[] = {"", I18N_NOOP("hoy"), I18N_NOOP("7 días"), I18N_NOOP("30 días"), I18N_NOOP("este año")};
    static const char *sizes[] = {"", "< 1 MB", "> 1 MB", "> 100 MB", "> 1 GB"};
    QStringList on;
    if (m_dateLimit) on << i18n(dates[m_dateLimit]);
    if (m_sizeLimit) on << i18n(sizes[m_sizeLimit]);
    m_limitsBtn->setText(on.isEmpty() ? i18n("Filtros") : i18n("Filtros: ") + on.join(QString::fromUtf8(" · ")));
    m_limitsBtn->setMinimumWidth(m_limitsBtn->fontMetrics().horizontalAdvance(m_limitsBtn->text()) + 24);   // never elided
    // keep the menu's ticks in step (closing the bar resets them)
    const QList<QAction *> acts = m_limitsBtn->menu()->actions();
    int group = -1, idx = 0;
    for (QAction *a : acts) {
        if (a->isSeparator()) {
            ++group;
            idx = 0;
            continue;
        }
        a->setChecked(idx++ == (group == 0 ? m_dateLimit : m_sizeLimit));
    }
    updateStatus();
    updateOverlay();
}

bool Pane::filterVisible() const { return m_filterBar && m_filterBar->isVisible(); }

void Pane::closeFilter()
{
    if (!m_filterBar->isVisible() && m_proxy->quickFilter().isEmpty()) return;
    const bool wasSearch = m_model->searching();
    m_filterBar->hide();
    m_filter->blockSignals(true);
    m_filter->clear();
    m_filter->blockSignals(false);
    m_proxy->setQuickFilter({});
    m_contents->setChecked(false);
    m_dateLimit = m_sizeLimit = 0;
    applyLimits();
    m_recursive->setChecked(Settings::get().searchRecursiveDefault);
    if (isVirtual()) m_proxy->setQuickFilter({});
    else if (wasSearch) m_model->setRoot(m_path);
    focusView();
}

// ------------------------------------------------------------------ status
void Pane::updateStatus()
{
    const int total = m_proxy->rowCount();
    const QModelIndexList sel = m_model->isLoading() ? QModelIndexList() : selectedItems();
    QString s;
    if (m_model->isLoading()) {
        s = i18n("Cargando…");
    } else if (sel.isEmpty()) {
        s = total == 1 ? i18n("1 elemento") : i18n("%1 elementos").arg(total);
    } else {
        qint64 bytes = 0;
        const FileEntry *one = nullptr;
        for (const QModelIndex &ix : sel) {
            const FileEntry *e = m_model->entry(sourceIndex(ix));
            if (!e) continue;
            one = e;
            if (!e->isDir) bytes += e->size;
        }
        if (sel.size() == 1 && one) s = i18n("«%1» seleccionado").arg(one->name);
        else s = i18n("%1 de %2 seleccionados").arg(sel.size()).arg(total);
        if (bytes > 0) s += " (" + FsModel::formatSize(bytes) + ")";
        // A picture or a video says its resolution, a song its bit rate,
        // where other files say when they changed. Read in the background
        // (FFmpeg opens the file); the status is written again when it is known.
        // Several photos: from when to when they were taken.
        QString media;
        QStringList photos;
        if (sel.size() > 1 && sel.size() <= 2000 && !Remote::isRemotePath(m_path) && !isAdmin()) {
            for (const QModelIndex &ix : sel) {
                const FileEntry *e = m_model->entry(sourceIndex(ix));
                if (!e || e->isDir || !e->mime.startsWith("image/")) {
                    photos.clear();
                    break;
                }
                photos << m_model->filePath(sourceIndex(ix));
            }
        }
        if (!photos.isEmpty()) {
            const QString key = "photos|" + photos.join('|');
            if (key != m_mediaKey) {
                m_mediaKey = key;
                m_mediaInfo.clear();
                m_mediaPending = true;
                QPointer<Pane> self(this);
                QThreadPool::globalInstance()->start([self, photos, key] {
                    const QString info = photoRange(photos);
                    QMetaObject::invokeMethod(qApp, [self, key, info] {
                        if (!self || self->m_mediaKey != key) return;
                        self->m_mediaPending = false;
                        self->m_mediaInfo = info;
                        self->updateStatus();
                    }, Qt::QueuedConnection);
                });
            }
            if (!m_mediaPending && !m_mediaInfo.isEmpty()) s += QString::fromUtf8("  ·  ") + i18n("fotos ") + m_mediaInfo;
        } else if (sel.size() == 1 && one && !one->isDir && !one->unreadable && one->size > 0
            && (one->mime.startsWith("image/") || one->mime.startsWith("video/") || one->mime.startsWith("audio/"))) {
            const QString path = m_model->filePath(sourceIndex(sel.first()));
            if (!Remote::isRemotePath(path) && !Admin::is(path)) {
                const QString key = path + '|' + QString::number(one->mtime);
                if (key != m_mediaKey) {
                    m_mediaKey = key;
                    m_mediaInfo.clear();
                    m_mediaPending = true;
                    QPointer<Pane> self(this);
                    QThreadPool::globalInstance()->start([self, path, key, mime = one->mime] {
                        const QString info = mediaBrief(path, mime);
                        QMetaObject::invokeMethod(qApp, [self, key, info] {
                            if (!self || self->m_mediaKey != key) return;   // another file by now
                            self->m_mediaPending = false;
                            self->m_mediaInfo = info;
                            self->updateStatus();
                        }, Qt::QueuedConnection);
                    });
                }
                media = m_mediaPending ? QStringLiteral("\x01") : m_mediaInfo;   // pending: say nothing yet, not the date and then this
            }
        }
        if (!media.isEmpty()) {
            if (media != QLatin1String("\x01")) s += QString::fromUtf8("  ·  ") + media;
        } else if (sel.size() == 1 && one && one->mtime > 0) {
            // Always with the time, unlike the Modified column ("4 sept")
            const QDateTime dt = QDateTime::fromSecsSinceEpoch(one->mtime);
            const qint64 days = dt.date().daysTo(QDate::currentDate());
            static const QLocale es = I18n::locale();
            const QString when = days == 0 ? i18n("hoy, ") + dt.toString(i18n("HH:mm"))
                                 : days == 1 ? i18n("ayer, ") + dt.toString(i18n("HH:mm"))
                                             : es.toString(dt, i18n("d MMM yyyy, HH:mm"));
            s += i18n("  ·  modificado ") + when;
        }
    }
    if (!m_gitSummary.isEmpty()) s += QString::fromUtf8("  ·  ") + m_gitSummary;
    if (m_freeBytes >= 0) s += i18n("  ·  %1 libres").arg(FsModel::formatSize(m_freeBytes));
    emit status(s);
}

void Pane::updateOverlay()
{
    QString text;
    if (!m_model->error().isEmpty()) text = m_model->error();
    else if (!m_model->isLoading() && m_proxy->rowCount() == 0)
        text = m_model->searching() && !isVirtual() ? i18n("Sin resultados")
               : !m_proxy->quickFilter().isEmpty() ? i18n("Nada coincide con «%1»").arg(m_proxy->quickFilter())
               : m_proxy->hasLimits() ? i18n("Nada coincide con los filtros")
               : m_path == Places::recent  ? i18n("No has abierto archivos últimamente")
               : m_path == Places::starred ? i18n("Nada destacado todavía: clic derecho → Destacar")
               : Tags::fromPlace(m_path) >= 0 ? i18n("Nada lleva esta etiqueta: clic derecho → Etiqueta")
               : isTrash() ? i18n("La papelera está vacía")
                           : i18n("Carpeta vacía");
    m_overlay->setText(text);
    m_overlay->setVisible(!text.isEmpty());
    m_overlay->setGeometry(m_overlay->parentWidget()->rect());
    m_overlay->raise();
    // A folder only root can read: offer the password, like Nautilus.
    const QString err = m_model->error();
    const bool locked = !err.isEmpty() && !isAdmin() && !isVirtual() && !isTrash() && m_path.startsWith('/') &&
                        !Remote::isRemotePath(m_path) && ::access(QFile::encodeName(m_path).constData(), R_OK | X_OK) != 0 && errno == EACCES;
    const bool retry = !err.isEmpty() && isAdmin();
    m_adminBtn->setVisible(locked || retry);
    if (locked || retry) {
        m_adminBtn->setText(locked ? i18n("Abrir como administrador") : i18n("Volver a intentarlo"));
        m_adminBtn->adjustSize();
        const QRect r = m_adminBtn->parentWidget()->rect();
        m_adminBtn->move((r.width() - m_adminBtn->width()) / 2, r.height() / 2 + 24);
        m_adminBtn->raise();
    }
}

// ------------------------------------------------------------ context menu
void Pane::showFolderMenu(const QPoint &globalPos)
{
    m_selection->clearSelection();
    contextMenu(globalPos, false);
}

// Items in root's folder: open (as copies), copy in and out, rename, delete.
void Pane::adminMenu(QMenu &m, const QStringList &sel)
{
    Icons &ic = Icons::get();
    bool allDirs = true, anyDir = false;
    for (const QModelIndex &r : selectedItems()) {
        const bool d = r.data(FsModel::IsDirRole).toBool();
        allDirs &= d;
        anyDir |= d;
    }
    if (allDirs) {
        m.addAction(ic.ui("open"), i18n("Abrir"), this, [this] { openSelection(); });
        m.addAction(ic.ui("newtab"), i18n("Abrir en pestaña nueva"), this, [this] { openSelection(true); });
        if (sel.size() == 1) m.addAction(ic.ui("split"), i18n("Abrir en el otro panel"), this, [this, sel] { emit openInOtherPane(sel[0]); });
    } else if (!anyDir) {
        m.addAction(ic.ui("open"), i18n("Abrir una copia de solo lectura"), this, [this, sel] { openAdminCopies(sel); });
        if (sel.size() == 1) m.addAction(ic.ui("info"), i18n("Vista previa"), QKeySequence("Space"), this, &Pane::showPreview);
    }
    m.addSeparator();
    m.addAction(ic.ui("cut"), i18n("Cortar"), QKeySequence::Cut, this, &Pane::cutSelection);
    m.addAction(ic.ui("copy"), i18n("Copiar"), QKeySequence::Copy, this, &Pane::copySelection);
    if (sel.size() == 1 && allDirs)
        m.addAction(ic.ui("paste"), i18n("Pegar dentro"), this, [sel] {
            bool cut;
            const QStringList s = FileOps::fromClipboard(&cut);
            if (s.isEmpty()) return;
            if (cut) FileOps::get().move(s, sel[0]);
            else FileOps::get().copy(s, sel[0]);
        })->setEnabled(!FileOps::fromClipboard(nullptr).isEmpty());
    m.addAction(ic.ui("copy"), i18n("Copiar ruta"), this, &Pane::copyPath);
    m.addSeparator();
    m.addMenu(transferMenu(false, &m));
    m.addSeparator();
    if (sel.size() == 1) m.addAction(ic.ui("edit"), i18n("Renombrar…"), QKeySequence("F2"), this, &Pane::renameSelected);
    m.addAction(ic.ui("cancel"), i18n("Eliminar definitivamente"), QKeySequence("Shift+Del"), this, &Pane::deleteSelection);
}

void Pane::compareWithOther()
{
    if (!m_other) return;
    auto *d = new CompareDialog(m_path, m_other->path(), this);
    d->setAttribute(Qt::WA_DeleteOnClose);
    QPointer<Pane> other = m_other;
    connect(d, &QDialog::finished, this, [this, other] {
        m_model->refresh();
        if (other) other->refresh();
    });
    d->show();
}

void Pane::findDuplicates(const QString &folder)
{
    auto *d = new DupesDialog(folder, this);
    d->setAttribute(Qt::WA_DeleteOnClose);
    connect(d, &DupesDialog::reveal, this, [this](const QString &p) { setPath(QFileInfo(p).absolutePath(), true, {p}); });
    connect(d, &QDialog::finished, this, [this] { m_model->refresh(); });
    d->show();
}

// Acciones: the user's scripts (Actions) that are for everything selected.
QMenu *Pane::actionsMenu(const QStringList &paths, QWidget *parent)
{
    auto *menu = new QMenu(i18n("Acciones"), parent);
    menu->setIcon(Icons::get().ui("terminal"));
    QMimeDatabase db;
    QStringList mimes;
    for (const QString &p : paths) mimes << (QFileInfo(p).isDir() ? QStringLiteral("inode/directory") : db.mimeTypeForFile(p).name());
    const QString cwd = isVirtual() ? QFileInfo(paths.value(0)).absolutePath() : Admin::localPart(m_path);
    for (const Actions::Action &a : Actions::all()) {
        if (!Actions::matches(a, mimes)) continue;
        menu->addAction(a.name, this, [this, a, paths, cwd] {
            Actions::run(a, paths, cwd, [self = QPointer<Pane>(this)](const QString &msg) {
                if (self) emit self->status(msg);
            });
        });
    }
    if (menu->isEmpty()) menu->addAction(i18n("Ninguna para esto"))->setEnabled(false);
    menu->addSeparator();
    menu->addAction(i18n("Abrir la carpeta de acciones"), this, [this] { setPath(Actions::folder()); });
    return menu;
}

// Etiqueta: a colour for the selection (checked when all of it has it).
QMenu *Pane::tagMenu(const QStringList &paths, QWidget *parent)
{
    auto *menu = new QMenu(i18n("Etiqueta"), parent);
    int common = paths.isEmpty() ? -1 : Tags::get().of(paths[0]);
    for (const QString &p : paths)
        if (Tags::get().of(p) != common) common = -2;
    menu->setIcon(Tags::icon(common >= 0 ? common : 4));
    for (int c = 0; c < Tags::kCount; ++c) {
        QAction *a = menu->addAction(Tags::icon(c), Tags::name(c), this, [paths, c] { Tags::get().set(paths, c); });
        a->setCheckable(true);
        a->setChecked(common == c);
    }
    menu->addSeparator();
    menu->addAction(i18n("Quitar etiqueta"), this, [paths] { Tags::get().set(paths, -1); })
        ->setEnabled(std::any_of(paths.begin(), paths.end(), [](const QString &p) { return Tags::get().of(p) >= 0; }));
    return menu;
}

void Pane::contextMenu(const QPoint &pos, bool onItem)
{
    QMenu m(this);
    Icons &ic = Icons::get();
    QStringList sel = selectedPaths();
    static const bool hyprland = qEnvironmentVariableIsSet("HYPRLAND_INSTANCE_SIGNATURE");
    if (isAdmin() && onItem && !sel.isEmpty()) {
        adminMenu(m, sel);
        m.exec(pos);
        return;
    }
    if (onItem && !sel.isEmpty()) {
        bool allDirs = true, anyDir = false, archive = false;
        QMimeDatabase db;
        for (const QString &p : sel) {
            bool d = QFileInfo(p).isDir();
            allDirs &= d;
            anyDir |= d;
            const QString mt = db.mimeTypeForFile(p, QMimeDatabase::MatchExtension).name();
            archive |= mt.contains("zip") || mt.contains("tar") || mt.contains("compressed") || mt.contains("7z") || mt.contains("rar");
        }
        if (isTrash()) {
            m.addAction(ic.ui("restore"), i18n("Restaurar"), this, &Pane::restoreSelection);
            m.addAction(ic.ui("trash"), i18n("Eliminar definitivamente"), this, &Pane::deleteSelection);
            m.addSeparator();
            m.addAction(ic.ui("info"), i18n("Propiedades"), QKeySequence("Alt+Return"), this, [this, sel] { emit propertiesRequested(sel); });
            m.exec(pos);
            return;
        }
        if (allDirs) {
            m.addAction(ic.ui("open"), i18n("Abrir"), this, [this] { openSelection(); });
            m.addAction(ic.ui("newtab"), i18n("Abrir en pestaña nueva"), this, [this] { openSelection(true); });
            if (sel.size() == 1) m.addAction(ic.ui("split"), i18n("Abrir en el otro panel"), this, [this, sel] { emit openInOtherPane(sel[0]); });
            if (hyprland) m.addMenu(workspaceMenu(sel, &m));
            m.addAction(ic.ui("terminal"), i18n("Abrir terminal aquí"), this, &Pane::openTerminal);
            if (haveSonata()) m.addAction(ic.ui("play"), i18n("Reproducir en Sonata"), this, [sel] { playInSonata(sel); });
            if (haveDiskPanel() && sel.size() == 1 && !isVirtual())
                m.addAction(ic.ui("disk"), i18n("Ver qué ocupa espacio"), this, [sel] { showDiskUsage(sel[0]); });
            if (sel.size() == 1 && !Remote::isRemotePath(sel[0]))
                m.addAction(ic.ui("copy"), i18n("Buscar duplicados…"), this, [this, sel] { findDuplicates(sel[0]); });
            if (sel.size() == 1 && !isTrash() && !Remote::isRemotePath(sel[0]))
                m.addAction(ic.ui("lock"), i18n("Abrir como administrador"), this, [this, sel] { openAsAdmin(sel[0]); });
        } else if (!anyDir) {
            const QString mime = db.mimeTypeForFile(sel[0]).name();
            const AppInfo *def = Apps::get().byId(Apps::get().defaultFor(mime));
            m.addAction(def ? Icons::get().app(def->icon) : ic.ui("open"), def ? i18n("Abrir con %1").arg(def->name) : i18n("Abrir"), this,
                        [this, sel] { openFiles(sel); });
            m.addMenu(openWithMenu(sel, &m));
            if (hyprland) m.addMenu(workspaceMenu(sel, &m));
            if (QMenu *img = imageMenu(sel, &m)) m.addMenu(img);
        }
        if (!isAdmin()) m.addMenu(actionsMenu(sel, &m));
        m.addSeparator();
        m.addAction(ic.ui("cut"), i18n("Cortar"), QKeySequence::Cut, this, &Pane::cutSelection);
        m.addAction(ic.ui("copy"), i18n("Copiar"), QKeySequence::Copy, this, &Pane::copySelection);
        if (sel.size() == 1 && allDirs)
            m.addAction(ic.ui("paste"), i18n("Pegar dentro"), this, [sel] {
                bool cut;
                QStringList s = FileOps::fromClipboard(&cut);
                if (s.isEmpty()) return;
                if (cut) FileOps::get().move(s, sel[0]);
                else FileOps::get().copy(s, sel[0]);
            })->setEnabled(!FileOps::fromClipboard(nullptr).isEmpty());
        m.addAction(ic.ui("copy"), i18n("Copiar ruta"), this, &Pane::copyPath);
        if (isVirtual() && sel.size() == 1) {
            const QString item = sel[0];
            m.addAction(ic.ui("open"), i18n("Abrir la carpeta que lo contiene"), this,
                        [this, item] { setPath(QFileInfo(item).absolutePath(), true, {item}); });
        }
        bool allStarred = true;
        for (const QString &x : sel) allStarred &= Starred::get().contains(x);
        if (allStarred) m.addAction(ic.ui("star"), i18n("Quitar de destacados"), this, [sel] { Starred::get().remove(sel); });
        else m.addAction(ic.ui("star"), i18n("Destacar"), this, [sel] { Starred::get().add(sel); });
        m.addMenu(tagMenu(sel, &m));
        m.addSeparator();
        m.addMenu(transferMenu(true, &m));
        m.addMenu(transferMenu(false, &m));
        m.addSeparator();
        m.addAction(ic.ui("edit"), sel.size() == 1 ? i18n("Renombrar…") : i18n("Renombrar en lote…"), QKeySequence("F2"), this,
                    &Pane::renameSelected);
        m.addAction(ic.ui("trash"), i18n("Mover a la papelera"), QKeySequence::Delete, this, &Pane::trashSelection);
        m.addAction(ic.ui("cancel"), i18n("Eliminar definitivamente"), QKeySequence("Shift+Del"), this, &Pane::deleteSelection);
        m.addSeparator();
        if (!isVirtual()) {   // these create things in the current folder
            if (archive) m.addAction(ic.ui("open"), i18n("Extraer aquí"), this, &Pane::extractSelection);
            m.addAction(ic.ui("copy"), i18n("Comprimir…"), this, &Pane::compressSelection);
            if (Crypto::haveGpg()) {
                bool anyEncrypted = false;
                for (const QString &x : sel) anyEncrypted |= Crypto::isEncrypted(x);
                if (anyEncrypted) m.addAction(ic.ui("unlock"), i18n("Descifrar aquí"), this, &Pane::decryptSelection);
                m.addAction(ic.ui("lock"), i18n("Comprimir y cifrar…"), this, &Pane::encryptSelection);
            }
            m.addAction(ic.ui("star"), i18n("Crear enlace"), this, &Pane::createLink);
        }
        if (sel.size() == 1 && allDirs) m.addAction(ic.ui("star"), i18n("Añadir a marcadores"), this, [this, sel] { emit bookmarkRequested(sel[0]); });
        if (!isVirtual() && !m_gitRoot.isEmpty()) {
            m.addSeparator();
            GitMenu::add(&m, this, m_gitRoot, m_path, sel, [this](const QString &s) { emit status(s); });
        }
        m.addSeparator();
        m.addAction(ic.ui("info"), i18n("Propiedades"), QKeySequence("Alt+Return"), this, [this, sel] { emit propertiesRequested(sel); });
    } else {
        if (isTrash()) {
            m.addAction(ic.ui("trash"), i18n("Vaciar papelera"), this, [this] { FileOps::askEmptyTrash(this); });
            m.exec(pos);
            return;
        }
        Undo &u = Undo::get();
        m.addAction(ic.ui("restore"), u.undoText(), QKeySequence::Undo, &u, &Undo::undo)->setEnabled(u.canUndo());
        m.addAction(ic.ui("restore"), u.redoText(), QKeySequence("Ctrl+Shift+Z"), &u, &Undo::redo)->setEnabled(u.canRedo());
        m.addSeparator();
        if (isAdmin()) {
            m.addAction(ic.ui("newfolder"), i18n("Nueva carpeta"), QKeySequence("Ctrl+Shift+N"), this, &Pane::newFolder);
            m.addAction(ic.ui("edit"), i18n("Nuevo archivo vacío"), this, &Pane::newFile);
            m.addAction(ic.ui("paste"), i18n("Pegar"), QKeySequence::Paste, this, &Pane::paste)->setEnabled(!FileOps::fromClipboard(nullptr).isEmpty());
            m.addSeparator();
            m.addAction(ic.ui("copy"), i18n("Copiar ruta de la carpeta"), this, &Pane::copyPath);
            m.addAction(ic.ui("restore"), i18n("Actualizar"), QKeySequence("F5"), this, &Pane::refresh);
            m.addAction(ic.ui("unlock"), i18n("Salir del modo administrador"), this, [this] { setPath(Admin::localPart(m_path)); });
        } else if (!isVirtual()) {
            m.addAction(ic.ui("newfolder"), i18n("Nueva carpeta"), QKeySequence("Ctrl+Shift+N"), this, &Pane::newFolder);
            m.addAction(ic.ui("edit"), i18n("Nuevo archivo vacío"), this, &Pane::newFile);
            m.addAction(ic.ui("paste"), i18n("Pegar"), QKeySequence::Paste, this, &Pane::paste)->setEnabled(!FileOps::fromClipboard(nullptr).isEmpty());
            m.addSeparator();
            m.addAction(ic.ui("terminal"), i18n("Abrir terminal aquí"), QKeySequence("Shift+F4"), this, &Pane::openTerminal);
            m.addAction(ic.ui("copy"), i18n("Copiar ruta de la carpeta"), this, &Pane::copyPath);
            if (haveSonata()) m.addAction(ic.ui("play"), i18n("Reproducir la carpeta en Sonata"), this, [this] { playInSonata({m_path}); });
            if (haveDiskPanel()) m.addAction(ic.ui("disk"), i18n("Ver qué ocupa espacio"), this, [this] { showDiskUsage(m_path); });
            if (!isTrash() && !Remote::isRemotePath(m_path))
                m.addAction(ic.ui("copy"), i18n("Buscar duplicados…"), this, [this] { findDuplicates(m_path); });
            if (m_other && m_other->path() != m_path && !m_other->isVirtual() && !m_other->isAdmin() && !m_other->isTrash() && !isTrash())
                m.addAction(ic.ui("split"), i18n("Comparar con el otro panel…"), this, &Pane::compareWithOther);
            if (!isTrash() && !Remote::isRemotePath(m_path))
                m.addAction(ic.ui("lock"), i18n("Abrir como administrador"), this, [this] { openAsAdmin(); });
            if (!m_gitRoot.isEmpty()) GitMenu::add(&m, this, m_gitRoot, m_path, {}, [this](const QString &s) { emit status(s); });
            else
                GitMenu::addInit(&m, this, m_path, [this](const QString &s) {
                    emit status(s);
                    refreshGit();
                });
        }
        m.addAction(i18n("Seleccionar todo"), QKeySequence::SelectAll, this, &Pane::selectAll);
        m.addSeparator();
        auto *viewMenu = m.addMenu(ic.ui("icons"), i18n("Vista"));
        const char *names[] = {I18N_NOOP("Iconos"), I18N_NOOP("Compacta"), I18N_NOOP("Lista"), I18N_NOOP("Lista detallada"), I18N_NOOP("Árbol"), I18N_NOOP("Columnas")};
        const char *glyphs[] = {"icons", "compact", "list", "details", "tree", "columns"};
        for (int i = 0; i < 6; ++i) {
            QAction *a = viewMenu->addAction(ic.ui(glyphs[i]), i18n(names[i]), this, [this, i] {
                setViewMode(ViewMode(i));
                Settings::get().viewMode = ViewMode(i);
                Settings::get().changed();
            });
            a->setCheckable(true);
            a->setChecked(int(m_mode) == i);
        }
        auto *sortMenu = m.addMenu(ic.ui("sort"), i18n("Ordenar por"));
        const char *cols[] = {I18N_NOOP("Nombre"), I18N_NOOP("Tamaño"), I18N_NOOP("Tipo"), I18N_NOOP("Fecha de modificación"), I18N_NOOP("Permisos"), I18N_NOOP("Propietario")};
        for (int i = 0; i < 6; ++i) {
            QAction *a = sortMenu->addAction(i18n(cols[i]), this, [i] {
                Settings::get().sortColumn = i;
                Settings::get().changed();
            });
            a->setCheckable(true);
            a->setChecked(Settings::get().sortColumn == i);
        }
        sortMenu->addSeparator();
        QAction *desc = sortMenu->addAction(i18n("Descendente"), this, [] {
            Settings::get().sortDescending = !Settings::get().sortDescending;
            Settings::get().changed();
        });
        desc->setCheckable(true);
        desc->setChecked(Settings::get().sortDescending);
        QAction *ff = sortMenu->addAction(i18n("Carpetas primero"), this, [] {
            Settings::get().foldersFirst = !Settings::get().foldersFirst;
            Settings::get().changed();
        });
        ff->setCheckable(true);
        ff->setChecked(Settings::get().foldersFirst);
        if (m_mode == ViewMode::Icons) {
            auto *groupMenu = m.addMenu(ic.ui("icons"), i18n("Agrupar por"));
            const char *groups[] = {I18N_NOOP("Sin agrupar"), I18N_NOOP("Tipo"), I18N_NOOP("Fecha de modificación")};
            for (int i = 0; i < 3; ++i) {
                QAction *a = groupMenu->addAction(i18n(groups[i]), this, [i] {
                    Settings::get().groupBy = i;
                    Settings::get().changed();
                });
                a->setCheckable(true);
                a->setChecked(Settings::get().groupBy == i);
            }
        }
        QAction *hid = m.addAction(ic.ui("hidden"), i18n("Mostrar archivos ocultos"), QKeySequence("Ctrl+H"), this, [] {
            Settings::get().showHidden = !Settings::get().showHidden;
            Settings::get().changed();
        });
        hid->setCheckable(true);
        hid->setChecked(Settings::get().showHidden);
        if (!isVirtual() && !isAdmin()) {
            m.addSeparator();
            m.addAction(ic.ui("star"), i18n("Añadir carpeta a marcadores"), QKeySequence("Ctrl+D"), this,
                        [this] { emit bookmarkRequested(m_path); });
            m.addAction(ic.ui("info"), i18n("Propiedades de la carpeta"), this, [this] { emit propertiesRequested({m_path}); });
        }
    }
    m.exec(pos);
}

// ------------------------------------------------------------------ events
bool Pane::eventFilter(QObject *o, QEvent *e)
{
    if (!m_overlay || !m_filter) return QFrame::eventFilter(o, e);   // still constructing
    if (o == m_filter && e->type() == QEvent::KeyPress) {
        auto *k = static_cast<QKeyEvent *>(e);
        if (k->key() == Qt::Key_Escape) {
            closeFilter();
            return true;
        }
        if (k->key() == Qt::Key_Down) {
            focusView();
            if (!m_selection->hasSelection() && m_proxy->rowCount() > 0)
                m_selection->setCurrentIndex(m_proxy->index(0, 0), QItemSelectionModel::ClearAndSelect | QItemSelectionModel::Rows);
            return true;
        }
    }
    if (o == m_overlay->parentWidget() && e->type() == QEvent::Resize) updateOverlay();
    if (e->type() == QEvent::Resize)
        for (QTreeView *t : {m_list, m_details, m_tree})
            if (t && o == t->viewport()) adjustColumns(t);
    if (o == m_title && e->type() == QEvent::ContextMenu) {
        emit activated(this);
        showFolderMenu(static_cast<QContextMenuEvent *>(e)->globalPos());
        return true;
    }
    if (o == m_title && e->type() == QEvent::Resize) updateTitle();
    if (o == m_title && e->type() == QEvent::MouseButtonPress) {
        emit activated(this);
        focusView();
    }

    // Mouse moves and paints of every viewport pass through here: find the
    // view by parent instead of searching all children.
    auto *v = qobject_cast<QAbstractItemView *>(o);
    QWidget *vp = nullptr;
    if (!v)
        if (auto *x = qobject_cast<QAbstractItemView *>(o->parent()); x && x->viewport() == o) {
            v = x;
            vp = x->viewport();
        }
    if (!v) return QFrame::eventFilter(o, e);

    switch (e->type()) {
    case QEvent::FocusIn:
        emit activated(this);
        break;
    case QEvent::MouseButtonPress: {
        emit activated(this);
        auto *me = static_cast<QMouseEvent *>(e);
        if (me->button() == Qt::BackButton) {
            back();
            return true;
        }
        if (me->button() == Qt::ForwardButton) {
            forward();
            return true;
        }
        if (vp && me->button() == Qt::MiddleButton && Settings::get().middleClickNewTab) {
            QModelIndex ix = v->indexAt(me->position().toPoint());
            if (ix.isValid() && ix.data(FsModel::IsDirRole).toBool()) {
                emit openInNewTab(ix.data(FsModel::PathRole).toString());
                return true;
            }
        }
        break;
    }
    case QEvent::DragMove:
    case QEvent::Drop: {
        // Within one view only a folder is a target: elsewhere the files are
        // already here, and the icon view would just shift them on its grid.
        auto *de = static_cast<QDropEvent *>(e);
        if (!vp || de->source() != v) break;
        const QModelIndex ix = v->indexAt(de->position().toPoint());
        if (ix.isValid() && ix.data(FsModel::IsDirRole).toBool() && !m_selection->isSelected(ix)) break;
        de->ignore();
        return true;
    }
    case QEvent::Wheel: {
        auto *we = static_cast<QWheelEvent *>(e);
        if (vp && (we->modifiers() & Qt::ControlModifier)) {
            zoom(we->angleDelta().y() > 0 ? 1 : -1);
            return true;
        }
        break;
    }
    case QEvent::KeyPress: {
        if (vp) break;
        auto *k = static_cast<QKeyEvent *>(e);
        const auto mods = k->modifiers() & ~Qt::KeypadModifier;
        if (k->key() == Qt::Key_Space && mods == Qt::NoModifier && !k->isAutoRepeat()) {
            showPreview();
            return true;
        }
        if ((k->key() == Qt::Key_Return || k->key() == Qt::Key_Enter) && !(mods & Qt::AltModifier)) {
            if (mods & Qt::ControlModifier) openSelection(true);
            else openSelection();
            return true;
        }
        if (k->key() == Qt::Key_Backspace && mods == Qt::NoModifier) {
            up();
            return true;
        }
        if (k->key() == Qt::Key_Escape && (m_filterBar->isVisible() || !m_proxy->quickFilter().isEmpty())) {
            closeFilter();
            return true;
        }
        if (Settings::get().typeToSearch && (mods == Qt::NoModifier || mods == Qt::ShiftModifier) && !k->text().isEmpty() &&
            k->text().at(0).isPrint() && !k->text().at(0).isSpace()) {
            showFilter(k->text());
            return true;
        }
        break;
    }
    default:
        break;
    }
    return QFrame::eventFilter(o, e);
}

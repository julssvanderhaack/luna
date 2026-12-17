// One file pane: path bar, six interchangeable views over the same model,
// quick filter / recursive search and every per-folder action.
#pragma once
#include "settings.h"
#include <QFrame>
#include <QModelIndex>
#include <QPointer>
#include <QStringList>
#include <functional>

class FsModel;
class SortProxy;
class QAbstractItemView;
class QColumnView;
class QItemSelectionModel;
class QLabel;
class QLineEdit;
class QListView;
class QMenu;
class QPushButton;
class QStackedWidget;
class QToolButton;
class QTreeView;

class QProcess;

class Pane : public QFrame {
    Q_OBJECT
public:
    explicit Pane(QWidget *parent = nullptr);
    ~Pane() override;
    void setPath(const QString &path, bool record = true, const QStringList &select = {});
    QString path() const { return m_path; }
    bool canBack() const { return !m_back.isEmpty(); }
    bool canForward() const { return !m_forward.isEmpty(); }
    void back();
    void forward();
    void up();
    void setViewMode(ViewMode m);
    ViewMode viewMode() const { return m_mode; }
    void zoom(int delta);
    void setActive(bool a);
    bool isTrash() const;
    bool isVirtual() const;   // Recientes or Destacados
    bool isAdmin() const;     // admin:///… : a folder of root's, through GVFS
    void openAsAdmin(const QString &localDir = {});   // empty: this folder
    QStringList selectedPaths() const;
    void applySettings();
    void focusView();
    // File chooser (luna --chooser): opening a file hands it to filesChosen
    // instead of an app; the filter hides files the asking app can't take.
    void setChooserMode(bool on) { m_chooser = on; }
    void setChooserFilter(const QStringList &globs, const QStringList &mimes, bool filesHidden = false);

    // actions (also used by the main window's shortcuts)
    void openSelection(bool newTab = false);
    void openWithDialog();
    void renameSelected();
    void newFolder();
    void newFile();
    void copySelection();
    void cutSelection();
    void paste();
    void trashSelection();
    void deleteSelection();
    void restoreSelection();
    void selectAll();
    void invertSelection();
    void showFilter(const QString &initial = {});
    void closeFilter();
    bool filterVisible() const;
    void refresh();
    void openTerminal();
    void showPreview();   // Space: quick look at the current item
    void applyLimits();   // date/size filters from the filter bar
    void refreshGit();    // repository state of this folder (names coloured, branch in the status bar)
    void watchMissingProgram(QProcess *proc, const QString &emptyDir = {});
    void runGit();
    void setSplitMode(bool split);
    void showFolderMenu(const QPoint &globalPos);
    void setOtherPane(Pane *other) { m_other = other; }
    void transferSelection(bool move, const QString &dest = {});   // empty dest: ask
    void copyPath();
    void compressSelection();
    void extractSelection();
    void encryptSelection();   // Kleopatra-style .gpg / .tar.gpg
    void decryptSelection();
    void createLink();
    void findDuplicates(const QString &folder);   // "Buscar duplicados…"
    void compareWithOther();                       // split view: "Comparar con el otro panel…"

signals:
    void pathChanged(const QString &path);
    void activated(Pane *pane);
    void status(const QString &text);
    void openInNewTab(const QString &path);
    void openInOtherPane(const QString &path);
    void bookmarkRequested(const QString &path);
    void propertiesRequested(const QStringList &paths);
    void historyChanged();
    void fileClicked(const QString &path);   // plain single click (not a double click)
    void filesChosen(const QStringList &paths);   // chooser mode: opened
    void selectionChanged();

protected:
    bool eventFilter(QObject *o, QEvent *e) override;

private:
    void repolishFrame();   // after "active"/"split" changed
    void applyFrameMargins();
    void applyGrouping();
    QAbstractItemView *view() const;
    QModelIndex sourceIndex(const QModelIndex &proxyIndex) const;
    QStringList pathsFor(const QModelIndexList &proxyRows) const;
    QModelIndexList selectedItems() const;
    void activateIndex(const QModelIndex &idx, bool newTab = false);
    void openFiles(const QStringList &paths);
    void contextMenu(const QPoint &globalPos, bool onItem);
    QMenu *openWithMenu(const QStringList &paths, QWidget *parent);
    QMenu *workspaceMenu(const QStringList &paths, QWidget *parent);   // "Abrir en el escritorio" (Hyprland)
    QMenu *imageMenu(const QStringList &paths, QWidget *parent);       // rotate/resize/convert (ImageMagick); null if not all images
    QMenu *transferMenu(bool move, QWidget *parent);
    QMenu *tagMenu(const QStringList &paths, QWidget *parent);   // colour labels
    QMenu *actionsMenu(const QStringList &paths, QWidget *parent);   // the user's scripts
    void handleDrop(const QList<QUrl> &urls, const QString &dest);
    void updateStatus();
    void updateTitle();
    void updateOverlay();
    void selectPaths(const QStringList &paths, bool edit = false);
    void setupView(QAbstractItemView *v);
    void applyIconSizes();
    void adjustColumns(QTreeView *t);
    bool recursiveSearch() const;
    bool notForAdmin();   // true (and says so) in an admin folder
    void adminMenu(QMenu &m, const QStringList &sel);
    void openAdminCopies(const QStringList &paths, bool preview = false);
    void adminOp(std::function<QString(QString *error)> op, const QString &failText);

    QString m_path;
    QStringList m_back, m_forward;
    ViewMode m_mode = ViewMode::Icons;
    FsModel *m_model = nullptr;
    SortProxy *m_proxy = nullptr;
    QItemSelectionModel *m_selection = nullptr;
    QWidget *m_title = nullptr;
    QLabel *m_titleLabel = nullptr;
    QStackedWidget *m_stack = nullptr;
    QListView *m_icons = nullptr, *m_compact = nullptr;
    QTreeView *m_list = nullptr, *m_details = nullptr, *m_tree = nullptr;
    QColumnView *m_columns = nullptr;
    QWidget *m_trashBar = nullptr;
    QWidget *m_filterBar = nullptr;
    QLineEdit *m_filter = nullptr;
    QToolButton *m_recursive = nullptr;
    QToolButton *m_contents = nullptr;    // search inside files (ripgrep)
    QToolButton *m_limitsBtn = nullptr;   // date/size filters menu
    int m_dateLimit = 0, m_sizeLimit = 0;
    QString m_gitRoot, m_gitSummary;      // repository holding this folder; "main ↑1  ·  3 cambios"
    class QFileSystemWatcher *m_gitWatch = nullptr;
    QTimer *m_gitTimer = nullptr;
    bool m_gitRunning = false, m_gitAgain = false;
    QLabel *m_overlay = nullptr;
    QPushButton *m_adminBtn = nullptr;   // under the overlay: "Abrir como administrador" / retry
    QStringList m_pendingSelect;
    bool m_pendingEdit = false;
    bool m_chooser = false;
    bool m_skipActivate = false;   // tree: the double click already toggled the folder
    class QTimer *m_clickTimer = nullptr;
    QString m_clickPath;
    qint64 m_freeBytes = -1;
    QString m_mediaKey, m_mediaInfo;   // status bar: the selected picture's/video's resolution or song's bit rate
    bool m_mediaPending = false;
    QList<int> m_sortKey;   // sort/filter settings last applied to the proxy
    QPointer<Pane> m_other;
};

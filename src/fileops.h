// Copy/move/delete jobs on worker threads, the freedesktop trash and a
// clipboard format compatible with Nautilus.
#pragma once
#include <QDateTime>
#include <QList>
#include <QObject>
#include <QPair>
#include <QPointer>
#include <QWidget>
#include <QStringList>
#include <QThread>
#include <atomic>

class Job : public QObject {
    Q_OBJECT
public:
    enum Kind { Copy, Move, Link, Delete, EmptyTrash, Restore, CopyTo, MoveTo };   // *To: exact target paths
    enum Answer { Replace, Skip, KeepBoth, Cancel };
    Job(Kind k, QStringList srcs, QString dest);
    Kind kind() const { return m_kind; }
    QString title() const;
    QStringList createdPaths() const { return m_created; }
    QList<QPair<QString, QString>> pairs() const { return m_pairs; }   // source -> what it became
    void setTargets(const QStringList &t) { m_targets = t; }
    void setReplaceAll() { m_sticky = Replace; }   // never ask: what is there is replaced
    bool touchesAdmin() const;   // some path is admin:// (root's folders)
    void start();
    void cancel() { m_cancel = true; }
    // The window that started it: the one that asks about conflicts and shows the errors.
    QWidget *window() const { return m_window; }
    void setWindow(QWidget *w) { m_window = w; }

signals:
    void progress(qint64 doneBytes, qint64 totalBytes, int doneFiles, int totalFiles, const QString &current);
    void finished(const QStringList &errors);
    void conflict(const QString &src, const QString &dst, int *answer, bool *applyAll);

private:
    void run();
    void scan(const QString &path);
    void done(const QString &src, const QString &dst);
    using Pairs = QList<QPair<QString, QString>>;
    void transfer(const QString &src, QString dst, bool move);
    // Copies (or moves) src to dst. `made` gets what is new at the
    // destination: the whole folder when it was created here, only what was
    // put inside when it was already there (undoing must leave the rest).
    bool place(const QString &src, const QString &dst, bool move, bool replace, Pairs *made);
    bool copyTree(const QString &src, const QString &dst, bool move, Pairs *made);
    bool copyFile(const QString &src, const QString &dst);
    bool removeTree(const QString &path, bool always = false);   // always: even when cancelled
    // `replace`: something is at dst and goes away once the new one is whole.
    QString resolve(const QString &src, const QString &dst, bool &skip, bool &replace);
    int answerFor(const QString &src, const QString &dst);   // asks (or the "apply to all" answer)
    bool adminItem(int i);   // false when item i is not about admin:// paths
    QString resolveAdmin(const QString &src, const QString &dst, bool &skip);

    Kind m_kind;
    QStringList m_srcs, m_errors, m_created, m_targets;
    QList<QPair<QString, QString>> m_pairs;
    QString m_dest;
    std::atomic<bool> m_cancel{false};
    qint64 m_totalBytes = 0, m_doneBytes = 0;
    int m_totalFiles = 0, m_doneFiles = 0;
    int m_sticky = -1;     // "apply to all" answer
    QThread *m_thread = nullptr;
    QPointer<QWidget> m_window;
};

class FileOps : public QObject {
    Q_OBJECT
public:
    static FileOps &get();
    Job *copy(const QStringList &srcs, const QString &dest);
    Job *move(const QStringList &srcs, const QString &dest);
    Job *link(const QStringList &srcs, const QString &dest);
    Job *deleteForever(const QStringList &paths);
    Job *emptyTrash();
    Job *restore(const QStringList &trashedPaths);
    // replace: overwrite what is at the targets without asking (syncing newer files)
    Job *copyTo(const QStringList &srcs, const QStringList &targets, bool replace = false);
    Job *moveTo(const QStringList &srcs, const QStringList &targets);
    // Returns error messages; `done` gets original -> path in the trash.
    QStringList trash(const QStringList &paths, QList<QPair<QString, QString>> *done = nullptr);
    // Off while undo/redo runs, so its own operations are not recorded.
    void setRecording(bool on) { m_recording = on; }

    static QString trashFiles();
    static QString trashInfo();
    static QString originalPath(const QString &trashed);
    // Removes for good what has been in the trash more than `days` days (by
    // the DeletionDate of its .trashinfo); returns how many items went.
    // Blocks: call it off the GUI thread.
    static int expireTrash(int days, const QDateTime &now);
    static QString uniqueName(const QString &dir, const QString &name);
    static void toClipboard(const QStringList &paths, bool cut);
    static QStringList fromClipboard(bool *cut);
    static bool sameDevice(const QString &a, const QString &b);
    static bool sameItem(const QString &a, const QString &b);   // the same entry, also through a linked folder
    static bool inside(const QString &path, const QString &folder);   // path is folder or is below it, whatever the spelling
    // Fails with EEXIST instead of overwriting what is at `to`, even a broken link.
    static bool renameNoReplace(const QString &from, const QString &to);
    static QString infoFile(const QString &trashed);
    static void askEmptyTrash(QWidget *parent);   // asks first, always   // its .trashinfo, in whichever disk's trash it is
    // Permissions a copy gets, like cp: setuid/setgid dropped; folders keep the sticky bit.
    static unsigned copiedMode(unsigned mode, bool dir) { return mode & (dir ? 01777u : 0777u); }

signals:
    void jobStarted(Job *job);

private:
    Job *startJob(Job *j);
    bool m_recording = true;
};

// Copy, move and delete jobs on a scratch folder: what lands on disk, the
// permissions it gets, and that links are never followed.
#include "fileops.h"
#include <QDateTime>
#include <QDir>
#include <QEventLoop>
#include <QFile>
#include <QFileInfo>
#include <QMutex>
#include <QTemporaryDir>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

namespace {
void write(const QString &path, const QByteArray &data)
{
    QFile f(path);
    QVERIFY(f.open(QIODevice::WriteOnly));
    f.write(data);
}

QByteArray read(const QString &path)
{
    QFile f(path);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray("<missing>");
}

unsigned modeOf(const QString &path)
{
    struct stat st;
    return lstat(QFile::encodeName(path).constData(), &st) == 0 ? st.st_mode & 07777 : 0;
}

struct Result {
    QStringList errors, conflicts;
    QList<QPair<QString, QString>> pairs;
};

// Runs a job to the end; conflicts get `answer` (asked from the worker thread,
// so the reply is direct, as MainWindow's blocking dialog would give).
Result run(Job::Kind kind, const QStringList &srcs, const QString &dest, int answer = Job::Cancel, const QStringList &targets = {})
{
    Result r;
    QMutex lock;
    auto *job = new Job(kind, srcs, dest);
    job->setTargets(targets);
    QObject::connect(job, &Job::conflict, job, [&](const QString &, const QString &dst, int *a, bool *) {
        QMutexLocker l(&lock);
        r.conflicts << dst;
        *a = answer;
    }, Qt::DirectConnection);
    QEventLoop loop;
    QObject::connect(job, &Job::finished, job, [&](const QStringList &errors) {
        r.errors = errors;
        r.pairs = job->pairs();
        QMetaObject::invokeMethod(&loop, &QEventLoop::quit, Qt::QueuedConnection);
    }, Qt::DirectConnection);
    QTimer::singleShot(30000, &loop, &QEventLoop::quit);
    job->start();
    loop.exec();
    return r;
}
}

class TestFileOps : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp{QDir::homePath() + "/scratch-XXXXXX"};   // same disk as the trash
    QString src, dst;

private slots:
    // each job's worker thread is freed by a deleteLater the next event
    // loop runs: let it run, or the last ones count as leaks under ASan
    void cleanup() { QTest::qWait(50); }

    void init()
    {
        QVERIFY(m_tmp.isValid());
        src = m_tmp.path() + "/src";
        dst = m_tmp.path() + "/dst";
        QDir(src).removeRecursively();
        QDir(dst).removeRecursively();
        QVERIFY(QDir().mkpath(src));
        QVERIFY(QDir().mkpath(dst));
    }

    void copyKeepsContentsAndTime()
    {
        write(src + "/a.txt", "hola");
        struct timespec t[2] = {{1000000000, 0}, {1000000000, 0}};
        QCOMPARE(utimensat(AT_FDCWD, QFile::encodeName(src + "/a.txt").constData(), t, 0), 0);
        const Result r = run(Job::Copy, {src + "/a.txt"}, dst);
        QVERIFY2(r.errors.isEmpty(), qPrintable(r.errors.join('\n')));
        QCOMPARE(read(dst + "/a.txt"), QByteArray("hola"));
        QCOMPARE(QFileInfo(dst + "/a.txt").lastModified().toSecsSinceEpoch(), 1000000000);
        QCOMPARE(read(src + "/a.txt"), QByteArray("hola"));
    }

    void copyTreeWithHiddenAndUnicode()
    {
        QVERIFY(QDir().mkpath(src + "/carpeta/ñandú"));
        write(src + "/carpeta/.oculto", "x");
        write(src + "/carpeta/ñandú/canción.flac", QByteArray(3 << 20, 'z'));   // more than one copy chunk
        const Result r = run(Job::Copy, {src + "/carpeta"}, dst);
        QVERIFY(r.errors.isEmpty());
        QCOMPARE(read(dst + "/carpeta/.oculto"), QByteArray("x"));
        QCOMPARE(QFileInfo(dst + "/carpeta/ñandú/canción.flac").size(), qint64(3 << 20));
    }

    void symlinkIsCopiedAsLink()
    {
        write(src + "/target", "t");
        QCOMPARE(symlink("target", QFile::encodeName(src + "/link").constData()), 0);
        QCOMPARE(symlink("/nowhere/at/all", QFile::encodeName(src + "/broken").constData()), 0);
        const Result r = run(Job::Copy, {src + "/link", src + "/broken"}, dst);
        QVERIFY(r.errors.isEmpty());
        QVERIFY(QFileInfo(dst + "/link").isSymLink());
        QCOMPARE(QFileInfo(dst + "/link").symLinkTarget(), dst + "/target");   // relative, as it was
        QVERIFY(QFileInfo(dst + "/broken").isSymLink());
    }

    void setuidAndSetgidAreDropped()
    {
        write(src + "/prog", "#!");
        QCOMPARE(chmod(QFile::encodeName(src + "/prog").constData(), 06755), 0);
        QVERIFY(QDir().mkpath(src + "/shared"));
        QCOMPARE(chmod(QFile::encodeName(src + "/shared").constData(), 03775), 0);
        const mode_t old = umask(022);
        const Result r = run(Job::Copy, {src + "/prog", src + "/shared"}, dst);
        umask(old);
        QVERIFY(r.errors.isEmpty());
        QCOMPARE(modeOf(dst + "/prog"), 0755u);
        QCOMPARE(modeOf(dst + "/shared"), 01775u);   // sticky stays, setgid goes
    }

    void copiedModeTable()
    {
        QCOMPARE(FileOps::copiedMode(0104755, false), 0755u);
        QCOMPARE(FileOps::copiedMode(0102755, false), 0755u);
        QCOMPARE(FileOps::copiedMode(041777, true), 01777u);
        QCOMPARE(FileOps::copiedMode(042775, true), 0775u);
    }

    void replaceOverSymlinkLeavesItsTargetAlone()
    {
        // dst/a.txt is a link to a file outside: replacing must swap the link,
        // never write through it.
        write(src + "/a.txt", "nuevo");
        write(m_tmp.path() + "/victima", "intacto");
        QCOMPARE(symlink(QFile::encodeName(m_tmp.path() + "/victima").constData(), QFile::encodeName(dst + "/a.txt").constData()), 0);
        const Result r = run(Job::Copy, {src + "/a.txt"}, dst, Job::Replace);
        QVERIFY(r.errors.isEmpty());
        QCOMPARE(r.conflicts.size(), 1);
        QVERIFY(!QFileInfo(dst + "/a.txt").isSymLink());
        QCOMPARE(read(dst + "/a.txt"), QByteArray("nuevo"));
        QCOMPARE(read(m_tmp.path() + "/victima"), QByteArray("intacto"));
    }

    void keepBothAndSkip()
    {
        write(src + "/a.txt", "nuevo");
        write(dst + "/a.txt", "viejo");
        Result r = run(Job::Copy, {src + "/a.txt"}, dst, Job::Skip);
        QCOMPARE(read(dst + "/a.txt"), QByteArray("viejo"));
        r = run(Job::Copy, {src + "/a.txt"}, dst, Job::KeepBoth);
        QVERIFY(r.errors.isEmpty());
        QCOMPARE(r.pairs.size(), 1);
        const QString made = r.pairs.first().second;
        QVERIFY(made != dst + "/a.txt");
        QCOMPARE(read(made), QByteArray("nuevo"));
        QCOMPARE(read(dst + "/a.txt"), QByteArray("viejo"));
    }

    void copyIntoSameFolderMakesUniqueName()
    {
        write(src + "/a.txt", "x");
        const Result r = run(Job::Copy, {src + "/a.txt"}, src);
        QVERIFY(r.errors.isEmpty());
        QCOMPARE(QDir(src).entryList(QDir::Files).size(), 2);
        QCOMPARE(FileOps::uniqueName(src, "nuevo.txt"), QString("nuevo.txt"));
        QVERIFY(FileOps::uniqueName(src, "a.txt") != "a.txt");
    }

    void noCopyIntoItself()
    {
        QVERIFY(QDir().mkpath(src + "/d/sub"));
        const Result r = run(Job::Copy, {src + "/d"}, src + "/d/sub");
        QCOMPARE(r.errors.size(), 1);
        QVERIFY(!QFileInfo::exists(src + "/d/sub/d"));
    }

    void moveRenames()
    {
        write(src + "/a.txt", "m");
        const Result r = run(Job::Move, {src + "/a.txt"}, dst);
        QVERIFY(r.errors.isEmpty());
        QVERIFY(!QFileInfo::exists(src + "/a.txt"));
        QCOMPARE(read(dst + "/a.txt"), QByteArray("m"));
    }

    void deleteDoesNotFollowLinks()
    {
        QVERIFY(QDir().mkpath(m_tmp.path() + "/fuera"));
        write(m_tmp.path() + "/fuera/importante", "no tocar");
        QVERIFY(QDir().mkpath(src + "/d"));
        QCOMPARE(symlink(QFile::encodeName(m_tmp.path() + "/fuera").constData(), QFile::encodeName(src + "/d/enlace").constData()), 0);
        const Result r = run(Job::Delete, {src + "/d"}, {});
        QVERIFY(r.errors.isEmpty());
        QVERIFY(!QFileInfo::exists(src + "/d"));
        QCOMPARE(read(m_tmp.path() + "/fuera/importante"), QByteArray("no tocar"));
    }

    // FALLO-01: replacing writes the new one aside first; a copy that fails
    // leaves what was there untouched
    void failedReplaceKeepsTheOld()
    {
        // /proc/self/mem opens, but reading its start fails with EIO, even
        // for root (CI runs as root, which reads files with no permissions)
        write(dst + "/mem", "viejo");
        const Result r = run(Job::Copy, {"/proc/self/mem"}, dst, Job::Replace);
        QCOMPARE(r.conflicts.size(), 1);
        QVERIFY(!r.errors.isEmpty());
        QCOMPARE(read(dst + "/mem"), QByteArray("viejo"));
        QCOMPARE(QDir(dst).entryList(QDir::AllEntries | QDir::Hidden | QDir::NoDotAndDotDot), QStringList{"mem"});   // no leftovers
    }

    void replaceFolderWithFileAndBack()
    {
        write(src + "/x", "archivo");
        QVERIFY(QDir().mkpath(dst + "/x/dentro"));
        Result r = run(Job::Copy, {src + "/x"}, dst, Job::Replace);
        QVERIFY2(r.errors.isEmpty(), qPrintable(r.errors.join('\n')));
        QCOMPARE(read(dst + "/x"), QByteArray("archivo"));
        QVERIFY(QDir().mkpath(src + "/y/sub"));
        write(dst + "/y", "estorbo");
        r = run(Job::Move, {src + "/y"}, dst, Job::Replace);
        QVERIFY(r.errors.isEmpty());
        QVERIFY(QFileInfo(dst + "/y/sub").isDir());
        QVERIFY(!QFileInfo::exists(src + "/y"));
    }

    // FALLO-02: the same folder reached through a link is still the same folder
    void sameFolderThroughALink()
    {
        write(src + "/a.txt", "único");
        QCOMPARE(symlink(QFile::encodeName(src).constData(), QFile::encodeName(dst + "/enlace").constData()), 0);
        const Result r = run(Job::Copy, {src + "/a.txt"}, dst + "/enlace", Job::Replace);
        QVERIFY(r.errors.isEmpty());
        QVERIFY(r.conflicts.isEmpty());
        QCOMPARE(read(src + "/a.txt"), QByteArray("único"));
        QCOMPARE(QDir(src).entryList(QDir::Files).size(), 2);   // a copy beside it
        QVERIFY(FileOps::sameItem(src + "/a.txt", dst + "/enlace/a.txt"));
        QVERIFY(FileOps::inside(dst + "/enlace/z", src));
    }

    // FALLO-03: replacing the folder that holds the source is refused
    void neverReplaceWhatHoldsTheSource()
    {
        QVERIFY(QDir().mkpath(src + "/d"));
        write(src + "/d/d", "dentro");
        const Result r = run(Job::Move, {src + "/d/d"}, src, Job::Replace);
        QCOMPARE(r.errors.size(), 1);
        QCOMPARE(read(src + "/d/d"), QByteArray("dentro"));
    }

    // FALLO-04: a copy merged into a folder that was there records only what it added
    void mergeRecordsOnlyWhatItAdded()
    {
        QVERIFY(QDir().mkpath(src + "/carpeta"));
        write(src + "/carpeta/nuevo.txt", "n");
        QVERIFY(QDir().mkpath(dst + "/carpeta"));
        write(dst + "/carpeta/viejo.txt", "v");
        const Result r = run(Job::Copy, {src + "/carpeta"}, dst);
        QVERIFY(r.errors.isEmpty());
        QCOMPARE(r.pairs.size(), 1);
        QCOMPARE(r.pairs.first().second, dst + "/carpeta/nuevo.txt");
        // a fresh folder is one item
        const Result r2 = run(Job::Copy, {src + "/carpeta"}, m_tmp.path());
        QCOMPARE(r2.pairs.size(), 1);
        QCOMPARE(r2.pairs.first().second, m_tmp.path() + "/carpeta");
        QDir(m_tmp.path() + "/carpeta").removeRecursively();
    }

    // FALLO-11: a broken link is something there too
    void renameNeverOverwrites()
    {
        write(src + "/a", "a");
        QCOMPARE(symlink("/no/existe", QFile::encodeName(src + "/roto").constData()), 0);
        QVERIFY(!FileOps::renameNoReplace(src + "/a", src + "/roto"));
        QCOMPARE(errno, EEXIST);
        QVERIFY(QFileInfo(src + "/roto").isSymLink());
        QVERIFY(FileOps::renameNoReplace(src + "/a", src + "/b"));
        QCOMPARE(read(src + "/b"), QByteArray("a"));
    }

    // FALLO-35: the trash of another disk keeps paths relative to that disk
    void otherDisksTrash()
    {
        const QString top = m_tmp.path() + "/disco";
        QVERIFY(QDir().mkpath(top + "/.Trash-1000/info"));
        QVERIFY(QDir().mkpath(top + "/.Trash-1000/files"));
        write(top + "/.Trash-1000/info/foto.jpg.trashinfo", "[Trash Info]\nPath=fotos/foto.jpg\nDeletionDate=2026-01-01T00:00:00\n");
        QCOMPARE(FileOps::infoFile(top + "/.Trash-1000/files/foto.jpg"), top + "/.Trash-1000/info/foto.jpg.trashinfo");
        QCOMPARE(FileOps::originalPath(top + "/.Trash-1000/files/foto.jpg"), top + "/fotos/foto.jpg");
        write(top + "/.Trash-1000/info/mal.trashinfo", "[Trash Info]\nPath=../../fuera\n");
        QCOMPARE(FileOps::originalPath(top + "/.Trash-1000/files/mal"), QString());
    }

    void trashAndRestore()
    {
        write(src + "/basura.txt", "b");
        QList<QPair<QString, QString>> done;
        const QStringList errors = FileOps::get().trash({src + "/basura.txt"}, &done);
        QVERIFY2(errors.isEmpty(), qPrintable(errors.join('\n')));
        QCOMPARE(done.size(), 1);
        QVERIFY(!QFileInfo::exists(src + "/basura.txt"));
        QVERIFY(done.first().second.startsWith(QDir::homePath()));   // the test's own HOME
        QCOMPARE(FileOps::originalPath(done.first().second), src + "/basura.txt");
        const Result r = run(Job::Restore, {done.first().second}, {});
        QVERIFY(r.errors.isEmpty());
        QCOMPARE(read(src + "/basura.txt"), QByteArray("b"));
    }
};

QTEST_GUILESS_MAIN(TestFileOps)
#include "tst_fileops.moc"

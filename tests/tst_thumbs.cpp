// Thumbnails: made once, then taken from the freedesktop cache on later
// visits instead of being decoded again; remade when the file changes.
#include "thumbs.h"
#include <QApplication>
#include <QCryptographicHash>
#include <QDateTime>
#include <QFileInfo>
#include <QImage>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>
#include <QUrl>
#include <sys/stat.h>
#include <utime.h>

namespace {
QString cachedFile(const QString &path)
{
    const QByteArray uri = QUrl::fromLocalFile(path).toEncoded();
    return QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation) + "/thumbnails/large/"
        + QString::fromLatin1(QCryptographicHash::hash(uri, QCryptographicHash::Md5).toHex()) + ".png";
}

ino_t inode(const QString &path)
{
    struct stat st{};
    return ::stat(QFile::encodeName(path).constData(), &st) == 0 ? st.st_ino : 0;
}

qint64 mtimeOf(const QString &path) { return QFileInfo(path).lastModified().toSecsSinceEpoch(); }

// Ask until the pixmap is there (the first call only queues the work).
QPixmap fetch(const QString &path)
{
    Thumbs &t = Thumbs::get();
    QSignalSpy ready(&t, &Thumbs::ready);
    QPixmap px = t.thumbnail(path, mtimeOf(path), "image/png");
    for (int i = 0; px.isNull() && i < 100; ++i) {
        ready.wait(100);
        px = t.thumbnail(path, mtimeOf(path), "image/png");
    }
    Thumbs::shutdown();   // the PNG is written after the pixmap is shown: wait for it
    return px;
}
}

class TestThumbs : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;

private slots:
    void cachedThumbnailIsReused()
    {
        const QString img = m_tmp.filePath("foto.png");
        QImage big(800, 600, QImage::Format_RGB32);
        big.fill(Qt::darkCyan);
        QVERIFY(big.save(img));

        const QPixmap first = fetch(img);
        QVERIFY(!first.isNull());
        QCOMPARE(first.width(), 256);
        const QString cache = cachedFile(img);
        QVERIFY2(QFileInfo::exists(cache), qPrintable(cache));
        const ino_t made = inode(cache);

        // A new visit: memory forgotten, the cached PNG must be read back
        // as it is (a regenerated one would be renamed into place: new inode).
        Thumbs::get().clearMemory();
        const QPixmap again = fetch(img);
        QVERIFY(!again.isNull());
        QCOMPARE(again.width(), 256);
        QCOMPARE(inode(cache), made);

        // The photo changes: its thumbnail is made again.
        struct utimbuf times{};
        times.actime = times.modtime = mtimeOf(img) - 3600;
        QCOMPARE(::utime(QFile::encodeName(img).constData(), &times), 0);
        Thumbs::get().clearMemory();
        QVERIFY(!fetch(img).isNull());
        QVERIFY(inode(cache) != made);
    }

    void cleanupTestCase() { Thumbs::shutdown(); }
};

QTEST_MAIN(TestThumbs)
#include "tst_thumbs.moc"

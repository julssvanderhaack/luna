// The Yaru icon themes that ship with Luna (data/icons): listed in the
// settings, marked as bundled, and really used once picked.
#include "icons.h"
#include "settings.h"
#include <QApplication>
#include <QDir>
#include <QIcon>
#include <QImage>
#include <QTest>

namespace {
QImage folderAt48()
{
    return QIcon::fromTheme("folder-documents").pixmap(48, 48).toImage().convertToFormat(QImage::Format_ARGB32);
}

void useTheme(const QString &t)
{
    Settings::get().iconTheme = t;
    Icons::get().reload();
}
} // namespace

class TestIcons : public QObject {
    Q_OBJECT
private slots:
    void bundledThemesAreListed()
    {
        Icons::get().reload();
        QVERIFY(!Icons::bundledDirs().isEmpty());
        QVERIFY(QFileInfo(Icons::bundledDirs().first() + "/Yaru/index.theme").exists());
        const QStringList themes = Icons::installedThemes();
        // all colour variants, light and dark; Yaru itself carries cursors
        // and used to be taken for a cursor theme
        for (const char *t : {"Yaru", "Yaru-dark", "Yaru-blue", "Yaru-blue-dark", "Yaru-purple", "Yaru-wartybrown-dark"})
            QVERIFY2(themes.contains(t), t);
        QVERIFY(Icons::isBundled("Yaru-blue"));
        QVERIFY(!Icons::isBundled("no-such-theme"));
    }

    void pickedVariantIsUsed()
    {
        useTheme("Yaru");
        QCOMPARE(QIcon::themeName(), QString("Yaru"));
        const QImage plain = folderAt48();
        QVERIFY(!plain.isNull());
        useTheme("Yaru-blue");
        QCOMPARE(QIcon::themeName(), QString("Yaru-blue"));
        const QImage blue = folderAt48();
        QVERIFY(!blue.isNull());
        QVERIFY(plain != blue);   // the variant's own folder, not the inherited one

        // a file type only the base theme draws still resolves (Inherits=Yaru)
        QVERIFY(!QIcon::fromTheme("text-x-generic").isNull());
        QVERIFY(!Icons::get().forMime("text/plain").isNull());
    }

    void followSystemAgain()
    {
        useTheme(QString());
        QVERIFY(!QIcon::themeName().isEmpty());
    }
};

QTEST_MAIN(TestIcons)
#include "tst_icons.moc"

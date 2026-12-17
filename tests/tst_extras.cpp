// Luna 1.6's additions: batch rename, duplicates, comparing two folders,
// colour labels, grouping the icon view, custom actions, the trash that
// empties itself, thumbnails of books, comics and fonts, the photos' date
// range, and the portal file chooser.
#include "actions.h"
#include "chooser.h"
#include "compare.h"
#include "dupes.h"
#include "fileops.h"
#include "fsmodel.h"
#include "groupview.h"
#include "pane.h"
#include "places.h"
#include "properties.h"
#include "renamedialog.h"
#include "settings.h"
#include "tags.h"
#include "thumbs.h"
#include <QApplication>
#include <QBuffer>
#include <QDirIterator>
#include <QScrollBar>
#include <QDir>
#include <QFile>
#include <QImage>
#include <QProcess>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>
#include <unistd.h>
#include <utime.h>

namespace {
void write(const QString &path, const QByteArray &data)
{
    QDir().mkpath(QFileInfo(path).absolutePath());
    QFile f(path);
    QVERIFY(f.open(QIODevice::WriteOnly));
    f.write(data);
}

void setMtime(const QString &path, qint64 secs)
{
    struct utimbuf t{secs, secs};
    ::utime(QFile::encodeName(path).constData(), &t);
}

QByteArray png(const QColor &c, int w = 40, int h = 60)
{
    QImage img(w, h, QImage::Format_RGB32);
    img.fill(c);
    QByteArray out;
    QBuffer b(&out);
    b.open(QIODevice::WriteOnly);
    img.save(&b, "PNG");
    return out;
}

bool zipUp(const QString &dir, const QString &zipPath, const QStringList &members)
{
    QProcess p;
    p.setWorkingDirectory(dir);
    p.start("zip", QStringList{"-q", "-X", "-0", zipPath} + members);
    return p.waitForFinished(10000) && p.exitCode() == 0;
}

QPixmap fetchThumb(const QString &path, const QString &mime)
{
    Thumbs &t = Thumbs::get();
    QSignalSpy ready(&t, &Thumbs::ready);
    const qint64 mtime = QFileInfo(path).lastModified().toSecsSinceEpoch();
    QPixmap px = t.thumbnail(path, mtime, mime);
    for (int i = 0; px.isNull() && i < 100; ++i) {
        ready.wait(100);
        px = t.thumbnail(path, mtime, mime);
    }
    return px;
}

QStringList names(const QList<Dupes::Group> &groups, int g, const QString &root)
{
    QStringList out;
    for (const QString &p : groups.value(g).paths) out << QDir(root).relativeFilePath(p);
    return out;
}
} // namespace

class TestExtras : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;

    QString dir(const QString &name)
    {
        const QString d = m_tmp.filePath(name);
        QDir(d).removeRecursively();
        QDir().mkpath(d);
        return d;
    }

private slots:
    void initTestCase()
    {
        QVERIFY(m_tmp.isValid());
        Settings::get().load();
    }

    // ---- batch rename
    void renameRules()
    {
        using namespace BatchRename;
        Rule r;
        r.mode = Rule::Replace;
        r.find = "IMG_";
        r.replace = "foto-";
        QCOMPARE(apply(r, {"IMG_1.jpg", "img_2.JPG", "otra.png"}, {}), QStringList({"foto-1.jpg", "foto-2.JPG", "otra.png"}));
        r.caseSensitive = true;
        QCOMPARE(apply(r, {"img_2.JPG"}, {}), QStringList({"img_2.JPG"}));

        r = Rule();
        r.mode = Rule::Replace;
        r.regex = true;
        r.find = "(\\d+)";
        r.replace = "n\\1";
        QCOMPARE(apply(r, {"a12.txt"}, {}), QStringList({"an12.txt"}));

        r = Rule();
        r.mode = Rule::Template;
        r.pattern = "Viaje {n}";
        QCOMPARE(apply(r, {"x.jpg", "y.jpg", "z.png"}, {}), QStringList({"Viaje 1.jpg", "Viaje 2.jpg", "Viaje 3.png"}));
        r.digits = 3;
        r.start = 9;
        QCOMPARE(apply(r, {"x.tar.gz"}, {}), QStringList({"Viaje 009.tar.gz"}));   // double extensions kept whole
        r.pattern = "{fecha} {nombre}";
        r.digits = 0;
        QCOMPARE(apply(r, {"a.txt"}, {QDateTime(QDate(2024, 3, 5), QTime(10, 0))}), QStringList({"2024-03-05 a.txt"}));

        r = Rule();
        r.mode = Rule::Add;
        r.prefix = "0-";
        r.suffix = "-fin";
        QCOMPARE(apply(r, {"nota.md"}, {}), QStringList({"0-nota-fin.md"}));
        r.keepExtension = false;
        QCOMPARE(apply(r, {"nota.md"}, {}), QStringList({"0-nota.md-fin"}));

        r = Rule();
        r.mode = Rule::Case;
        r.caseMode = Rule::Title;
        QCOMPARE(apply(r, {"mi gran FOTO.JPG"}, {}), QStringList({"Mi Gran Foto.JPG"}));
        r.caseMode = Rule::Upper;
        QCOMPARE(apply(r, {"abc.txt"}, {}), QStringList({"ABC.txt"}));
    }

    void renameProblemsAndSwap()
    {
        using namespace BatchRename;
        const QString d = dir("rename");
        write(d + "/a.txt", "A");
        write(d + "/b.txt", "B");
        write(d + "/c.txt", "C");
        QVERIFY(!problem(d, "", {""}, {"a.txt"}).isEmpty());
        QVERIFY(!problem(d, "x/y", {"x/y"}, {"a.txt"}).isEmpty());
        QVERIFY(!problem(d, "..", {".."}, {"a.txt"}).isEmpty());
        QVERIFY(!problem(d, "z.txt", {"z.txt", "z.txt"}, {"a.txt", "b.txt"}).isEmpty());
        QVERIFY(!problem(d, "c.txt", {"c.txt"}, {"a.txt"}).isEmpty());   // taken by a file left alone
        QVERIFY(problem(d, "b.txt", {"b.txt", "a.txt"}, {"a.txt", "b.txt"}).isEmpty());   // a swap is fine

        QStringList errors;
        const auto done = run({d + "/a.txt", d + "/b.txt"}, {"b.txt", "a.txt"}, &errors);
        QVERIFY(errors.isEmpty());
        QCOMPARE(done.size(), 2);
        QFile a(d + "/a.txt"), b(d + "/b.txt");
        QVERIFY(a.open(QIODevice::ReadOnly) && b.open(QIODevice::ReadOnly));
        QCOMPARE(a.readAll(), QByteArray("B"));
        QCOMPARE(b.readAll(), QByteArray("A"));
        QCOMPARE(QDir(d).entryList(QDir::Files | QDir::Hidden).size(), 3);   // no temporary names left behind
    }

    // ---- duplicates
    void duplicates()
    {
        const QString d = dir("dupes");
        const QByteArray big(200 * 1024, 'x');
        QByteArray bigOther = big;
        bigOther[150 * 1024] = 'y';   // same size, same first 64 KB, other contents
        write(d + "/uno.bin", big);
        write(d + "/sub/dos.bin", big);
        write(d + "/tres.bin", big);
        write(d + "/casi.bin", bigOther);
        write(d + "/p1.txt", "hola");
        write(d + "/p2.txt", "hola");
        write(d + "/.oculto.txt", "hola");
        write(d + "/vacio1", "");
        write(d + "/vacio2", "");
        setMtime(d + "/tres.bin", 1000000);
        setMtime(d + "/uno.bin", 2000000);
        setMtime(d + "/sub/dos.bin", 3000000);

        std::atomic<bool> cancel{false};
        auto groups = Dupes::find(d, false, 1, cancel);
        QCOMPARE(groups.size(), 2);
        QCOMPARE(names(groups, 0, d), QStringList({"tres.bin", "uno.bin", "sub/dos.bin"}));   // most space first, oldest first
        QCOMPARE(groups[0].size, qint64(big.size()));
        QCOMPARE(names(groups, 1, d).size(), 2);

        groups = Dupes::find(d, true, 1, cancel);
        QCOMPARE(names(groups, 1, d).size(), 3);   // the hidden copy too
        groups = Dupes::find(d, false, 1024, cancel);
        QCOMPARE(groups.size(), 1);

        cancel = true;
        QVERIFY(Dupes::find(d, false, 1, cancel).isEmpty());
    }

    // ---- comparing two folders
    void compare()
    {
        const QString a = dir("cmpA"), b = dir("cmpB");
        write(a + "/igual.txt", "x");
        write(b + "/igual.txt", "x");
        write(a + "/solo-a.txt", "a");
        write(b + "/solo-b.txt", "b");
        write(a + "/nuevo.txt", "1");
        write(b + "/nuevo.txt", "2");
        write(a + "/sub/viejo.txt", "1");
        write(b + "/sub/viejo.txt", "2");
        write(a + "/tam.txt", "corto");
        write(b + "/tam.txt", "más largo");
        write(a + "/carpeta-a/f", "");
        setMtime(a + "/igual.txt", 5000000);
        setMtime(b + "/igual.txt", 5000001);   // within the tolerance
        setMtime(a + "/nuevo.txt", 6000000);
        setMtime(b + "/nuevo.txt", 5000000);
        setMtime(a + "/sub/viejo.txt", 5000000);
        setMtime(b + "/sub/viejo.txt", 6000000);
        setMtime(a + "/tam.txt", 5000000);
        setMtime(b + "/tam.txt", 5000000);

        std::atomic<bool> cancel{false};
        QHash<QString, Compare::State> state;
        for (const Compare::Item &i : Compare::run(a, b, false, cancel)) state.insert(i.rel, i.state);
        QCOMPARE(state.value("igual.txt", Compare::OnlyA), Compare::Same);
        QCOMPARE(state.value("solo-a.txt", Compare::Same), Compare::OnlyA);
        QCOMPARE(state.value("solo-b.txt", Compare::Same), Compare::OnlyB);
        QCOMPARE(state.value("nuevo.txt", Compare::Same), Compare::NewerA);
        QCOMPARE(state.value("sub/viejo.txt", Compare::Same), Compare::NewerB);
        QCOMPARE(state.value("tam.txt", Compare::Same), Compare::Differs);
        QCOMPARE(state.value("carpeta-a", Compare::Same), Compare::OnlyA);
        QVERIFY(!state.contains("carpeta-a/f"));   // one item for the whole folder
    }

    // ---- colour labels
    void tags()
    {
        const QString d = dir("tags");
        write(d + "/a", "");
        write(d + "/b", "");
        Tags &t = Tags::get();
        QSignalSpy changed(&t, &Tags::changed);
        t.set({d + "/a"}, 0);
        t.set({d + "/b"}, 3);
        QCOMPARE(t.of(d + "/a"), 0);
        QCOMPARE(t.of(d + "/b"), 3);
        QCOMPARE(t.used(), QList<int>({0, 3}));
        QVERIFY(changed.count() >= 2);
        QCOMPARE(Tags::fromPlace(Tags::place(3)), 3);
        QCOMPARE(Tags::fromPlace(d), -1);
        QVERIFY(Places::isVirtual(Tags::place(3)));
        QCOMPARE(Places::displayName(Tags::place(3)), Tags::name(3));

        t.remap({{d + "/b", d + "/c"}});
        QCOMPARE(t.of(d + "/b"), -1);
        QCOMPARE(t.of(d + "/c"), 3);
        QCOMPARE(t.paths(3), QStringList({d + "/c"}));
        t.set({d + "/a", d + "/c"}, -1);
        QVERIFY(t.used().isEmpty());
    }

    // FALLO-10: swapping two labelled names keeps both labels
    void tagsSwap()
    {
        const QString d = dir("tagswap");
        Tags &t = Tags::get();
        t.set({d + "/a"}, 1);
        t.set({d + "/b"}, 4);
        t.remap({{d + "/a", d + "/b"}, {d + "/b", d + "/a"}});
        QCOMPARE(t.of(d + "/a"), 4);
        QCOMPARE(t.of(d + "/b"), 1);
        t.set({d + "/a", d + "/b"}, -1);
    }

    // FALLO-05: hard links are one file, not copies to free
    void duplicatesSkipHardLinks()
    {
        const QString d = dir("dupeslinks");
        write(d + "/uno", "mismo contenido");
        QCOMPARE(::link(QFile::encodeName(d + "/uno").constData(), QFile::encodeName(d + "/enlace").constData()), 0);
        std::atomic<bool> cancel{false};
        QVERIFY(Dupes::find(d, false, 1, cancel).isEmpty());
        write(d + "/copia", "mismo contenido");
        QCOMPARE(Dupes::find(d, false, 1, cancel).size(), 1);
        QCOMPARE(Dupes::find(d, false, 1, cancel).first().paths.size(), 2);
    }

    // ---- grouping the icon view
    void grouping()
    {
        const QString d = dir("groups");
        const qint64 now = QDateTime::currentSecsSinceEpoch();
        write(d + "/hoy.txt", "x");
        write(d + "/foto.png", png(Qt::red));
        write(d + "/viejo.txt", "x");
        QDir().mkpath(d + "/carpeta");
        setMtime(d + "/hoy.txt", now);
        setMtime(d + "/foto.png", now);
        setMtime(d + "/viejo.txt", QDateTime(QDate(2001, 6, 1), QTime(12, 0)).toSecsSinceEpoch());

        Settings::get().groupBy = 1;
        Pane pane;
        pane.resize(900, 600);
        pane.setViewMode(ViewMode::Icons);
        pane.show();
        pane.setPath(d);
        auto *view = pane.findChild<GroupedIconView *>();
        QVERIFY(view);
        QTRY_COMPARE(view->model()->rowCount(), 4);
        QTRY_VERIFY(view->grouped());
        QTRY_COMPARE(int(view->headings().size()), 3);   // folder, pictures, documents (or "file")
        QCOMPARE(view->headings()[0].count, 1);
        // the items sit below their heading and don't overlap it
        const QModelIndex first = view->model()->index(0, 0);
        QCOMPARE(first.data(FsModel::IsDirRole).toBool(), true);
        QVERIFY(view->visualRect(first).top() + view->verticalScrollBar()->value() >= view->headings()[0].rect.bottom());

        Settings::get().groupBy = 2;
        pane.applySettings();   // what the window does on Settings::updated
        QTRY_COMPARE(int(view->headings().size()), 2);
        QStringList labels;
        for (const auto &h : view->headings()) labels << h.label;
        QCOMPARE(labels.first(), QString("Hoy"));
        QCOMPARE(labels.last(), QString("2001"));

        Settings::get().groupBy = 0;
        pane.applySettings();
        QTRY_VERIFY(!view->grouped());
    }

    // ---- custom actions
    void actions()
    {
        auto a = Actions::parse("/x/convertir.sh", "#!/bin/sh\n# Nombre: Convertir a MP3\n# Tipos: audio/*; video/mp4\n# Terminal: sí\n");
        QCOMPARE(a.name, QString("Convertir a MP3"));
        QVERIFY(a.terminal);
        QVERIFY(Actions::matches(a, {"audio/flac", "video/mp4"}));
        QVERIFY(!Actions::matches(a, {"audio/flac", "image/png"}));   // every item must fit
        QVERIFY(!Actions::matches(a, {"inode/directory"}));

        auto plain = Actions::parse("/x/subir.sh", "#!/bin/sh\necho\n");
        QCOMPARE(plain.name, QString("subir"));
        QVERIFY(!plain.terminal);
        QVERIFY(Actions::matches(plain, {"text/plain"}));
        QVERIFY(!Actions::matches(plain, {"inode/directory"}));   // files only by default

        auto folders = Actions::parse("/x/git.sh", "# Tipos: carpeta\n");
        QVERIFY(Actions::matches(folders, {"inode/directory"}));
        QVERIFY(!Actions::matches(folders, {"text/plain"}));

        // the folder comes with a (non-executable) example, which isn't listed
        const QString f = Actions::folder();
        QVERIFY(QFileInfo(f).isDir());
        QVERIFY(!QDir(f).entryList(QDir::Files).isEmpty());
        QVERIFY(Actions::all().isEmpty());
        write(f + "/hola.sh", "#!/bin/sh\n# Nombre: Hola\ntouch \"$1.hecho\"\n");
        QFile(f + "/hola.sh").setPermissions(QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
        const auto all = Actions::all();
        QCOMPARE(all.size(), 1);
        const QString d = dir("actions");
        write(d + "/doc.txt", "x");
        QString failure;
        Actions::run(all.first(), {d + "/doc.txt"}, d, [&](const QString &m) { failure = m; });
        QTRY_VERIFY(QFileInfo::exists(d + "/doc.txt.hecho"));
        QVERIFY(failure.isEmpty());
    }

    // ---- the trash that empties itself
    void trashExpiry()
    {
        const QString files = FileOps::trashFiles(), info = FileOps::trashInfo();
        QDir().mkpath(files);
        QDir().mkpath(info);
        const QDateTime now(QDate(2026, 6, 1), QTime(12, 0));
        auto put = [&](const QString &name, const QDateTime &when) {
            write(files + '/' + name, "x");
            write(info + '/' + name + ".trashinfo",
                  "[Trash Info]\nPath=/tmp/" + name.toUtf8() + "\nDeletionDate=" + when.toString(Qt::ISODate).toUtf8() + "\n");
        };
        put("viejo", now.addDays(-40));
        put("reciente", now.addDays(-3));
        QDir().mkpath(files + "/carpeta-vieja/dentro");
        write(info + "/carpeta-vieja.trashinfo", "[Trash Info]\nPath=/tmp/c\nDeletionDate=" + now.addDays(-100).toString(Qt::ISODate).toUtf8() + "\n");

        QCOMPARE(FileOps::expireTrash(0, now), 0);   // "Nunca"
        QCOMPARE(FileOps::expireTrash(30, now), 2);
        QVERIFY(!QFileInfo::exists(files + "/viejo"));
        QVERIFY(!QFileInfo::exists(info + "/viejo.trashinfo"));
        QVERIFY(!QFileInfo::exists(files + "/carpeta-vieja"));
        QVERIFY(QFileInfo::exists(files + "/reciente"));
        QVERIFY(QFileInfo::exists(info + "/reciente.trashinfo"));
    }

    // ---- thumbnails of comics, books and fonts
    void bookThumbs()
    {
        QVERIFY(Thumbs::canThumb("application/epub+zip", 1000));
        QVERIFY(Thumbs::canThumb("application/vnd.comicbook+zip", 1000));
        QVERIFY(Thumbs::canThumb("font/ttf", 1000));
        Settings::get().thumbBooks = false;
        QVERIFY(!Thumbs::canThumb("application/epub+zip", 1000));
        Settings::get().thumbBooks = true;

        if (QStandardPaths::findExecutable("zip").isEmpty()) QSKIP("zip is needed to make the test archives");
        const QString d = dir("books");
        // a comic: the first page in natural order (2 before 10)
        write(d + "/c/page10.png", png(Qt::blue));
        write(d + "/c/page2.png", png(Qt::red));
        QVERIFY(zipUp(d + "/c", d + "/tebeo.cbz", {"page10.png", "page2.png"}));
        QPixmap comic = fetchThumb(d + "/tebeo.cbz", "application/vnd.comicbook+zip");
        QVERIFY(!comic.isNull());
        QColor mid = comic.toImage().pixelColor(comic.width() / 2, comic.height() / 2);
        QVERIFY2(mid.red() > 200 && mid.blue() < 60, qPrintable(mid.name()));

        // a book: the cover the OPF names, not the first picture
        write(d + "/e/mimetype", "application/epub+zip");
        write(d + "/e/META-INF/container.xml",
              "<?xml version=\"1.0\"?><container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">"
              "<rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>");
        write(d + "/e/OEBPS/content.opf",
              "<?xml version=\"1.0\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\"><metadata/><manifest>"
              "<item id=\"a\" href=\"img/aaa.png\" media-type=\"image/png\"/>"
              "<item id=\"cov\" href=\"img/portada.png\" media-type=\"image/png\" properties=\"cover-image\"/>"
              "</manifest></package>");
        write(d + "/e/OEBPS/img/aaa.png", png(Qt::red));
        write(d + "/e/OEBPS/img/portada.png", png(Qt::green));
        QVERIFY(zipUp(d + "/e", d + "/libro.epub", {"mimetype", "META-INF/container.xml", "OEBPS/content.opf", "OEBPS/img/aaa.png", "OEBPS/img/portada.png"}));
        QPixmap book = fetchThumb(d + "/libro.epub", "application/epub+zip");
        QVERIFY(!book.isNull());
        mid = book.toImage().pixelColor(book.width() / 2, book.height() / 2);
        QVERIFY2(mid.green() > 200 && mid.red() < 60, qPrintable(mid.name()));

        // a font: a sample card, if there's a font file around to try
        QString ttf;
        for (const QString &root : QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, "fonts", QStandardPaths::LocateDirectory) + QStringList{"/usr/share/fonts"})
            for (QDirIterator it(root, {"*.ttf"}, QDir::Files, QDirIterator::Subdirectories); it.hasNext() && ttf.isEmpty();) ttf = it.next();
        if (ttf.isEmpty()) QSKIP("no .ttf font to make a sample of");
        QFile::copy(ttf, d + "/letra.ttf");
        QPixmap font = fetchThumb(d + "/letra.ttf", "font/ttf");
        QVERIFY(!font.isNull());
        Thumbs::shutdown();
    }

    // ---- the status bar: when several photos were taken
    void photoRange()
    {
        const QString d = dir("photos");
        write(d + "/a.png", png(Qt::red));
        write(d + "/b.png", png(Qt::red));
        setMtime(d + "/a.png", QDateTime(QDate(2024, 3, 3), QTime(12, 0)).toSecsSinceEpoch());
        setMtime(d + "/b.png", QDateTime(QDate(2025, 1, 9), QTime(12, 0)).toSecsSinceEpoch());
        const QString both = ::photoRange({d + "/a.png", d + "/b.png"});
        QVERIFY2(both.startsWith("del ") && both.contains("2024") && both.contains("2025"), qPrintable(both));
        setMtime(d + "/b.png", QDateTime(QDate(2024, 3, 3), QTime(18, 0)).toSecsSinceEpoch());
        const QString same = ::photoRange({d + "/a.png", d + "/b.png"});
        QVERIFY2(same.startsWith("todas del ") && same.contains("2024"), qPrintable(same));
    }

    // ---- the file chooser's filter and answers
    void chooserFilter()
    {
        const QString d = dir("chooser");
        write(d + "/foto.png", png(Qt::red));
        write(d + "/FOTO2.PNG", png(Qt::red));
        write(d + "/nota.txt", "x");
        QDir().mkpath(d + "/sub");
        Chooser::registerTypes();

        QVariantMap options;
        options.insert("multiple", true);
        options.insert("current_folder", QFile::encodeName(d) + '\0');
        Chooser::Filter images{"Imágenes", {{0, "*.png"}}};
        options.insert("filters", QVariant::fromValue(QList<Chooser::Filter>{images, Chooser::Filter{"Texto", {{1, "text/*"}}}}));
        ChooserDialog dlg(ChooserDialog::Open, "Abrir", options);
        dlg.show();
        auto *pane = dlg.findChild<Pane *>();
        QVERIFY(pane);
        QAbstractItemView *view = nullptr;
        QTRY_VERIFY((view = [&]() -> QAbstractItemView * {
            for (auto *v : pane->findChildren<QAbstractItemView *>())
                if (v->isVisible() && v->model() && v->model()->rowCount() == 3) return v;
            return nullptr;
        }()));   // sub, foto.png, FOTO2.PNG: the text file is filtered out
        QCOMPARE(dlg.filterIndex(), 0);

        pane->selectAll();
        dlg.accept();
        QCOMPARE(dlg.result(), int(QDialog::Accepted));
        QStringList got = dlg.uris();
        got.sort();
        QCOMPARE(got, QStringList({QUrl::fromLocalFile(d + "/FOTO2.PNG").toString(), QUrl::fromLocalFile(d + "/foto.png").toString()}));

        // saving: the name typed, in the folder shown
        QVariantMap save;
        save.insert("current_name", "nuevo.txt");
        save.insert("current_folder", QFile::encodeName(d) + '\0');
        ChooserDialog s(ChooserDialog::Save, {}, save);
        s.show();
        QTRY_COMPARE(s.findChild<Pane *>()->path(), d);
        s.accept();
        QCOMPARE(s.uris(), QStringList({QUrl::fromLocalFile(d + "/nuevo.txt").toString()}));
    }

    void chooserSetup()
    {
        // Ajustes puts luna first in the user's portals.conf and takes it out again
        qputenv("XDG_CURRENT_DESKTOP", "Prueba");
        qputenv("XDG_DESKTOP_PORTAL_DIR", QFile::encodeName(m_tmp.path()));   // "installed": no pkexec
        write(m_tmp.filePath("luna.portal"), "[portal]\n");
        const QString conf = Chooser::portalsConf();
        QVERIFY(conf.endsWith("/xdg-desktop-portal/prueba-portals.conf"));
        write(conf, "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=folio;gtk\n"
                    "org.freedesktop.impl.portal.Secret=gnome-keyring\n");
        QVERIFY(!Chooser::isEnabled());
        QVERIFY(Chooser::isInstalled());
        QCOMPARE(Chooser::setEnabled(true, false), QString());
        QVERIFY(Chooser::isEnabled());
        QFile f(conf);
        QVERIFY(f.open(QIODevice::ReadOnly));
        QCOMPARE(f.readAll(), QByteArray("[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=luna;folio;gtk\n"
                                         "org.freedesktop.impl.portal.Secret=gnome-keyring\n"));
        f.close();
        const QString service = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation)
                                + "/dbus-1/services/org.freedesktop.impl.portal.desktop.luna.service";
        QVERIFY(QFileInfo::exists(service));
        QCOMPARE(Chooser::setEnabled(false, false), QString());
        QVERIFY(!Chooser::isEnabled());
        QVERIFY(f.open(QIODevice::ReadOnly));
        QVERIFY(f.readAll().contains("FileChooser=folio;gtk\n"));
    }
};

QTEST_MAIN(TestExtras)
#include "tst_extras.moc"

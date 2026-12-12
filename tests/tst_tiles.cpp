// The icon view's tiles in the "Files" icon style (a flat folder, the kind's
// drawing with the extension on a badge, pictures with rounded corners, a
// text's first lines, and the count or size under the name), and the gap
// between the window's modules (Ajustes → Apariencia).
#include "fsmodel.h"
#include "mainwindow.h"
#include "pane.h"
#include "properties.h"
#include "settings.h"
#include "theme.h"
#include "thumbs.h"
#include "tiles.h"
#include <QApplication>
#include <QFile>
#include <QLayout>
#include <QListView>
#include <QPainter>
#include <QSplitter>
#include <QTemporaryDir>
#include <QTest>

namespace {
void write(const QString &path, const QByteArray &data)
{
    QFile f(path);
    QVERIFY(f.open(QIODevice::WriteOnly));
    f.write(data);
}

QListView *iconView(Pane &p)
{
    for (QListView *v : p.findChildren<QListView *>())
        if (v->viewMode() == QListView::IconMode) return v;
    return nullptr;
}

QModelIndex indexOf(QListView *v, const QString &name)
{
    for (int r = 0; r < v->model()->rowCount(); ++r)
        if (v->model()->index(r, 0).data().toString() == name) return v->model()->index(r, 0);
    return {};
}

// How many pixels of `img` are close to `want`.
int inkOf(const QImage &img, const QColor &want)
{
    int n = 0;
    for (int y = 0; y < img.height(); ++y)
        for (int x = 0; x < img.width(); ++x) {
            const QColor c = img.pixelColor(x, y);
            if (std::abs(c.red() - want.red()) + std::abs(c.green() - want.green()) + std::abs(c.blue() - want.blue()) < 24) ++n;
        }
    return n;
}
} // namespace

class TestTiles : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;

private slots:
    void initTestCase()
    {
        Theme::get().load();
        Theme::get().applyToApp();
        QDir d(m_tmp.path());
        QVERIFY(d.mkpath("Llena") && d.mkpath("Hueca"));
        for (const char *n : {"a", "b", "c"}) write(d.filePath(QString("Llena/") + n), "x");
        write(d.filePath("notas.txt"), "primera línea\nsegunda\n");
        write(d.filePath("hoja.xlsx"), QByteArray(2000, '\1'));
        write(d.filePath("Programa-1.0-x86_64.AppImage"), QByteArray(3000, '\1'));
    }

    void badges()
    {
        QCOMPARE(Tiles::badge("Baby List para Silvi.xlsx"), QString("XLSX"));
        QCOMPARE(Tiles::badge("balenaEtcher-1.7.9-ia32 (1).AppImage"), QString("APPI"));   // four characters at most
        QCOMPARE(Tiles::badge("copia.tar.gz"), QString("GZ"));
        QCOMPARE(Tiles::badge("Makefile"), QString());
        QCOMPARE(Tiles::badge(".bashrc"), QString());              // a hidden file's name, not an extension
        QCOMPARE(Tiles::badge("1. Introducción al tema"), QString());
        QCOMPARE(Tiles::badge("raro."), QString());
    }

    void folderHasATab()
    {
        const QRectF r(10, 10, 100, 74);
        for (qreal radius : {0.0, 6.0}) {
            const QPainterPath f = Tiles::folderPath(r, radius);
            QVERIFY(r.adjusted(-0.5, -0.5, 0.5, 0.5).contains(f.boundingRect()));
            QVERIFY(f.contains(QPointF(25, 12.5)));    // the tab, top left
            QVERIFY(!f.contains(QPointF(90, 12.5)));   // nothing beside it
            QVERIFY(f.contains(QPointF(90, 20)));      // the body, full width
            QVERIFY(f.contains(r.center()));
        }
    }

    void picturesKeepTheirShape()
    {
        const QRectF art(0, 0, 128, 96);
        QCOMPARE(Tiles::pictureRect(art, QSizeF(100, 200), false), QRectF(40, 0, 48, 96));   // a page: whole, centred
        const QRectF frame = Tiles::pictureRect(art, QSizeF(1920, 1080), true);              // a video: fills the box
        QVERIFY(frame.contains(art));
        QCOMPARE(frame.height(), 96.0);
        QCOMPARE(Tiles::artSize(96), QSize(128, 96));
    }

    void kindsHaveColours()
    {
        const Theme &t = Theme::get();
        QCOMPARE(Tiles::kindColor("spreadsheet"), t.green);
        QCOMPARE(Tiles::kindColor("package"), t.yellow);
        QCOMPARE(Tiles::kindColor("file"), t.fgDim);
    }

    void textPeek()
    {
        QVERIFY(Thumbs::readsAsText("text/plain"));
        QVERIFY(Thumbs::readsAsText("application/json"));
        QVERIFY(!Thumbs::readsAsText("application/pdf"));
        QCOMPARE(Thumbs::peekLines("\n\nuno\n\tdos  \n\n"), QStringList({"uno", "    dos"}));
        QVERIFY(Thumbs::peekLines(QByteArray("ab\0cd", 5)).isEmpty());   // binary after all
        QCOMPARE(Thumbs::peekLines(QByteArray(100, 'x') + "\n").first().size(), 64);
        QCOMPARE(Thumbs::peekLines(QByteArray("l\n").repeated(40)).size(), 16);
    }

    // In the pane: the model hands the tile its lines and its count, and the
    // tile draws them (the badge in the kind's colour, the count under the name).
    void tilesInThePane()
    {
        Settings &s = Settings::get();
        s.iconStyle = 0;
        s.viewMode = ViewMode::Icons;
        Pane p;
        p.resize(700, 600);
        p.show();
        p.setViewMode(ViewMode::Icons);
        p.setPath(m_tmp.path());
        QListView *v = iconView(p);
        QVERIFY(v);
        QTRY_VERIFY_WITH_TIMEOUT(v->model()->rowCount() >= 5, 5000);
        const QSize plain = v->gridSize();

        s.iconStyle = 2;
        p.applySettings();
        QVERIFY(v->gridSize().width() > plain.width());   // a wider art box and a line of details

        const QModelIndex notes = indexOf(v, "notas.txt");
        QVERIFY(notes.isValid());
        QTRY_COMPARE_WITH_TIMEOUT(notes.data(FsModel::PeekRole).toStringList(), QStringList({"primera línea", "segunda"}), 5000);
        QVERIFY(indexOf(v, "hoja.xlsx").data(FsModel::PeekRole).toStringList().isEmpty());
        QVERIFY(indexOf(v, "Llena").data(FsModel::ThumbRole).value<QPixmap>().isNull());

        // folders are counted in the background
        const QModelIndex full = indexOf(v, "Llena");
        QTRY_COMPARE_WITH_TIMEOUT(full.data(FsModel::SizeRole).toLongLong(), 3, 5000);
        QTRY_COMPARE_WITH_TIMEOUT(indexOf(v, "Hueca").data(FsModel::SizeRole).toLongLong(), 0, 5000);

        // every item keeps inside its cell
        for (int r = 0; r < v->model()->rowCount(); ++r) {
            const QRect rect = v->visualRect(v->model()->index(r, 0));
            QVERIFY(rect.width() <= v->gridSize().width() && rect.height() <= v->gridSize().height());
        }

        // drawn: the spreadsheet's green (drawing and badge), nothing of it on the folder
        const Theme &t = Theme::get();
        const QImage sheet = v->viewport()->grab(v->visualRect(indexOf(v, "hoja.xlsx"))).toImage();
        QVERIFY(inkOf(sheet, t.green) > 40);
        const QImage folder = v->viewport()->grab(v->visualRect(full)).toImage();
        QCOMPARE(inkOf(folder, t.green), 0);
        // selected: the folder takes the accent, outline and name
        const int before = inkOf(folder, t.accent);
        v->selectionModel()->select(full, QItemSelectionModel::ClearAndSelect);
        QVERIFY(inkOf(v->viewport()->grab(v->visualRect(full)).toImage(), t.accent) > before + 100);
        s.iconStyle = 0;
    }

    // The status bar: a selected picture says its resolution instead of its date.
    void statusSaysResolution()
    {
        QImage img(320, 200, QImage::Format_RGB32);
        img.fill(Qt::darkCyan);
        const QString png = m_tmp.path() + "/foto.png";
        QVERIFY(img.save(png));
        QCOMPARE(mediaBrief(png, "image/png"), QString::fromUtf8("320 × 200"));
        QCOMPARE(mediaBrief(m_tmp.path() + "/notas.txt", "text/plain"), QString());
        QCOMPARE(mediaBrief(m_tmp.path() + "/no-existe.mp4", "video/mp4"), QString());

        Pane p;
        p.resize(700, 600);
        p.show();
        p.setViewMode(ViewMode::Icons);
        QString status;
        connect(&p, &Pane::status, this, [&status](const QString &s) { status = s; });
        p.setPath(m_tmp.path());
        QListView *v = iconView(p);
        QTRY_VERIFY_WITH_TIMEOUT(indexOf(v, "foto.png").isValid(), 5000);
        v->selectionModel()->select(indexOf(v, "foto.png"), QItemSelectionModel::ClearAndSelect);
        QTRY_VERIFY_WITH_TIMEOUT(status.contains(QString::fromUtf8("320 × 200")), 5000);
        QVERIFY(!status.contains("modificado"));
        // any other file still says when it changed
        v->selectionModel()->select(indexOf(v, "notas.txt"), QItemSelectionModel::ClearAndSelect);
        QTRY_VERIFY_WITH_TIMEOUT(status.contains("modificado"), 5000);
        QVERIFY(!status.contains(QString::fromUtf8("×")));
    }

    // Together: the bands touch. Apart: a gap around and between them.
    void moduleGap()
    {
        Settings &s = Settings::get();
        s.restoreSession = false;
        s.moduleGap = 0;
        qApp->setStyleSheet(Theme::get().styleSheet());
        MainWindow w({m_tmp.path()});
        w.resize(900, 600);
        w.show();
        QLayout *l = w.centralWidget()->layout();
        QCOMPARE(l->contentsMargins().left(), 0);
        QCOMPARE(l->spacing(), 0);
        QVERIFY(!Theme::get().styleSheet().contains("QFrame#termBox"));

        s.moduleGap = 1;
        emit s.updated();   // as Ajustes does: every window applies them
        QCOMPARE(l->contentsMargins().left(), 6);
        QCOMPARE(l->contentsMargins().top(), 6);
        QCOMPARE(l->spacing(), 6);
        QVERIFY(qApp->styleSheet().contains("QFrame#termBox"));   // the cards' rules are in
        Pane *pane = w.pane();
        QVERIFY(pane->layout()->contentsMargins().left() > 0);    // its views stay inside the card's border
        // split: the two panes are the cards, the page adds no margin of its own
        w.page()->setSplit(true);
        QCOMPARE(w.page()->layout()->contentsMargins().left(), 0);
        w.page()->setSplit(false);

        s.moduleGap = 0;
        emit s.updated();   // as Ajustes does: every window applies them
        QCOMPARE(l->contentsMargins().left(), 0);
        QCOMPARE(l->spacing(), 0);
        QCOMPARE(w.pane()->layout()->contentsMargins().left(), 0);
        w.page()->setSplit(true);
        QCOMPARE(w.page()->layout()->contentsMargins().left(), 6);   // as before: tiles with room around them
    }

    void cleanupTestCase()
    {
        FsModel::shutdown();
        Thumbs::shutdown();
    }
};

int main(int argc, char **argv)
{
    qputenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/luna-test-bus");
    qputenv("GIO_USE_VFS", "local");
    QApplication app(argc, argv);
    TestTiles t;
    return QTest::qExec(&t, argc, argv);
}
#include "tst_tiles.moc"

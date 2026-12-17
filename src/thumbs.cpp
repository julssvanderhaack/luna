#include "thumbs.h"
#include "office.h"
#include "archives.h"
#include "settings.h"
#include <QCoreApplication>
#include <QFontDatabase>
#include <QPainter>
#include <QRegularExpression>
#include <QXmlStreamReader>
#include <QCryptographicHash>
#include <QThread>
#include <QDir>
#include <QFile>
#include <QImageReader>
#include <QImageWriter>
#include <QProcess>
#include <QStandardPaths>
#include <QTemporaryFile>
#include <QThreadPool>
#include <QUrl>
#include <atomic>
#include <QDateTime>
#include <QMutex>
#include <QTransform>
#include <exiv2/exiv2.hpp>
#include <poppler-qt6.h>
#include <malloc.h>
#include <sys/resource.h>
#include <unistd.h>

namespace {
constexpr int kSize = 256;

QThreadPool &pool()
{
    static QThreadPool *p = [] {
        auto *t = new QThreadPool;
        t->setMaxThreadCount(std::max(2, QThread::idealThreadCount() - 1));
        return t;
    }();
    return *p;
}

QString cacheDir(const char *sub)
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation) + "/thumbnails/" + sub;
}

QString hashFor(const QString &path)
{
    QByteArray uri = QUrl::fromLocalFile(path).toEncoded();
    return QString::fromLatin1(QCryptographicHash::hash(uri, QCryptographicHash::Md5).toHex());
}

QImage fit(const QImage &img)
{
    if (img.isNull()) return img;
    if (img.width() <= kSize && img.height() <= kSize) return img;
    return img.scaled(kSize, kSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
}

// Thumb::MTime of a cached thumbnail, read from the PNG's own tEXt chunks.
// QImageReader::text() can't be used: Qt 6.12 splits text at the first ':'
// and turns "Thumb::MTime" into a key "Thumb", so a cache lookup through it
// never matched and every visible thumbnail was made again on each visit.
qint64 pngMTime(const QString &file)
{
    QFile f(file);
    if (!f.open(QIODevice::ReadOnly)) return -1;
    const QByteArray head = f.read(64 * 1024);   // text chunks come before the pixels
    if (!head.startsWith("\x89PNG\r\n\x1a\n")) return -1;
    qsizetype at = 8;
    while (at + 12 <= head.size()) {
        const auto *b = reinterpret_cast<const uchar *>(head.constData() + at);
        const quint32 len = quint32(b[0]) << 24 | quint32(b[1]) << 16 | quint32(b[2]) << 8 | b[3];
        const QByteArray type = head.mid(at + 4, 4);
        if (type == "IDAT" || type == "IEND" || len > quint32(head.size() - at - 12)) break;
        if (type == "tEXt" || type == "iTXt") {
            const QByteArray data = head.mid(at + 8, len);
            const int nul = data.indexOf('\0');
            if (nul > 0 && data.left(nul) == "Thumb::MTime") {
                QByteArray value = data.mid(nul + 1);
                // iTXt: compression flag, method, language\0, translated keyword\0
                if (type == "iTXt") {
                    if (value.size() < 2 || value.at(0) != 0) return -1;
                    const int lang = value.indexOf('\0', 2);
                    const int key = lang < 0 ? -1 : value.indexOf('\0', lang + 1);
                    if (key < 0) return -1;
                    value = value.mid(key + 1);
                }
                bool ok = false;
                const qint64 t = value.trimmed().toLongLong(&ok);
                return ok ? t : -1;
            }
        }
        at += 12 + qsizetype(len);
    }
    return -1;
}

// Last time each thumbnail was asked for (by painting): jobs for items that
// scrolled away long ago are skipped and simply requested again later.
QMutex wantedMutex;
QHash<QString, qint64> wanted;

bool stillWanted(const QString &key)
{
    QMutexLocker l(&wantedMutex);
    return QDateTime::currentMSecsSinceEpoch() - wanted.value(key, 0) < 2500;
}

void lowerThreadPriority()
{
    static thread_local bool done = false;
    if (done) return;
    done = true;
    setpriority(PRIO_PROCESS, gettid(), 10);   // pool threads only make thumbnails
}

// The small JPEG preview most cameras and phones embed in the EXIF data:
// decodes in a few milliseconds, good enough until the real one is ready.
QImage exifPreview(const QString &path)
{
    try {
        auto image = Exiv2::ImageFactory::open(QFile::encodeName(path).toStdString());
        if (!image) return {};
        image->readMetadata();
        Exiv2::ExifData &ex = image->exifData();
        if (ex.empty()) return {};
        Exiv2::ExifThumbC thumb(ex);
        Exiv2::DataBuf buf = thumb.copy();
        if (buf.size() == 0) return {};
        QImage img = QImage::fromData(buf.c_data(), int(buf.size()));
        if (img.isNull() || std::max(img.width(), img.height()) < 96) return {};
        auto o = ex.findKey(Exiv2::ExifKey("Exif.Image.Orientation"));
        if (o != ex.end()) {
            QTransform t;
            switch (o->toInt64()) {
            case 3: t.rotate(180); break;
            case 6: t.rotate(90); break;
            case 8: t.rotate(270); break;
            default: break;
            }
            if (!t.isIdentity()) img = img.transformed(t);
        }
        return img;
    } catch (const std::exception &) {
        return {};
    }
}

bool isComic(const QString &mime)
{
    return mime == "application/vnd.comicbook+zip" || mime == "application/vnd.comicbook-rar" || mime == "application/x-cbz"
           || mime == "application/x-cbr" || mime == "application/x-cb7" || mime == "application/x-cbt";
}

bool isFont(const QString &mime)
{
    return mime == "font/ttf" || mime == "font/otf" || mime == "font/collection" || mime == "application/x-font-ttf"
           || mime == "application/x-font-otf" || mime == "font/woff" || mime == "font/woff2";
}

bool isPictureName(const QString &name)
{
    static const QStringList ext = {".jpg", ".jpeg", ".png", ".webp", ".gif", ".bmp", ".avif", ".jxl"};
    return std::any_of(ext.begin(), ext.end(), [&](const QString &e) { return name.endsWith(e, Qt::CaseInsensitive); });
}

QImage scaledDown(const QImage &img)
{
    if (img.isNull()) return img;
    return fit(img.width() > kSize || img.height() > kSize ? img.scaled(kSize, kSize, Qt::KeepAspectRatio, Qt::SmoothTransformation) : img);
}

// A comic's first page: the first picture inside it, in natural order.
QImage comicCover(const QString &path)
{
    const Archive::Listing l = Archive::list(path, 5000);
    QStringList pages;
    for (const Archive::Entry &e : l.entries)
        if (!e.isDir && !e.encrypted && isPictureName(e.path) && !e.path.contains("__MACOSX")) pages << e.path;
    if (pages.isEmpty()) return {};
    // natural order (page2 before page10) whatever the locale
    auto natural = [](const QString &a, const QString &b) {
        int i = 0, j = 0;
        while (i < a.size() && j < b.size()) {
            if (a[i].isDigit() && b[j].isDigit()) {
                int ei = i, ej = j;
                while (ei < a.size() && a[ei].isDigit()) ++ei;
                while (ej < b.size() && b[ej].isDigit()) ++ej;
                const QString na = a.mid(i, ei - i).remove(QRegularExpression("^0+")), nb = b.mid(j, ej - j).remove(QRegularExpression("^0+"));
                if (na.size() != nb.size()) return na.size() < nb.size();
                if (na != nb) return na < nb;
                i = ei;
                j = ej;
                continue;
            }
            const int c = QString::compare(a.mid(i, 1), b.mid(j, 1), Qt::CaseInsensitive);
            if (c) return c < 0;
            ++i;
            ++j;
        }
        return a.size() - i < b.size() - j;
    };
    std::sort(pages.begin(), pages.end(), natural);
    return scaledDown(QImage::fromData(Archive::read(path, pages.first(), 40 << 20)));
}

// An EPUB's cover, as its package file names it (EPUB 3's cover-image or
// EPUB 2's <meta name="cover">), else a picture called cover, else the first.
QImage epubCover(const QString &path)
{
    QString opf;
    {
        QXmlStreamReader x(Archive::read(path, "META-INF/container.xml", 1 << 20));
        while (!x.atEnd() && opf.isEmpty())
            if (x.readNext() == QXmlStreamReader::StartElement && x.name() == QLatin1String("rootfile")) opf = x.attributes().value("full-path").toString();
    }
    QString href;
    if (!opf.isEmpty()) {
        QHash<QString, QString> byId;
        QString coverId;
        QXmlStreamReader x(Archive::read(path, opf, 4 << 20));
        while (!x.atEnd()) {
            if (x.readNext() != QXmlStreamReader::StartElement) continue;
            const QXmlStreamAttributes a = x.attributes();
            if (x.name() == QLatin1String("item")) {
                byId.insert(a.value("id").toString(), a.value("href").toString());
                if (a.value("properties").toString().split(' ').contains("cover-image")) href = a.value("href").toString();
            } else if (x.name() == QLatin1String("meta") && a.value("name") == QLatin1String("cover")) {
                coverId = a.value("content").toString();
            }
        }
        if (href.isEmpty() && !coverId.isEmpty()) href = byId.value(coverId);
        if (!href.isEmpty()) {
            const QString base = opf.contains('/') ? opf.section('/', 0, -2) + '/' : QString();
            href = QDir::cleanPath(base + QUrl::fromPercentEncoding(href.toUtf8()));
        }
    }
    if (href.isEmpty() || !isPictureName(href)) {
        QString first;
        for (const Archive::Entry &e : Archive::list(path, 5000).entries) {
            if (e.isDir || !isPictureName(e.path)) continue;
            if (first.isEmpty()) first = e.path;
            if (e.path.contains("cover", Qt::CaseInsensitive)) {
                first = e.path;
                break;
            }
        }
        href = first;
    }
    return href.isEmpty() ? QImage() : scaledDown(QImage::fromData(Archive::read(path, href, 40 << 20)));
}

// A type face: "Aa" and its name, set in it, on a light card.
QImage fontSample(const QString &path)
{
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly) || f.size() > (64 << 20)) return {};
    const int id = QFontDatabase::addApplicationFontFromData(f.readAll());
    if (id < 0) return {};
    const QStringList families = QFontDatabase::applicationFontFamilies(id);
    QImage img;
    if (!families.isEmpty()) {
        img = QImage(kSize, kSize, QImage::Format_ARGB32_Premultiplied);
        img.fill(QColor(0xf6, 0xf5, 0xf1));
        QPainter p(&img);
        p.setRenderHint(QPainter::Antialiasing);
        p.setRenderHint(QPainter::TextAntialiasing);
        p.setPen(QColor(0x22, 0x22, 0x22));
        QFont big(families.first());
        big.setPixelSize(kSize * 46 / 100);
        p.setFont(big);
        p.drawText(QRect(0, 0, kSize, kSize * 72 / 100), Qt::AlignCenter, QStringLiteral("Aa"));
        QFont small(families.first());
        small.setPixelSize(kSize / 11);
        p.setFont(small);
        p.setPen(QColor(0x55, 0x55, 0x55));
        p.drawText(QRect(kSize / 16, kSize * 72 / 100, kSize - kSize / 8, kSize / 5), Qt::AlignCenter | Qt::TextWordWrap,
                   QFontMetrics(small).elidedText(families.first(), Qt::ElideRight, (kSize - kSize / 8) * 2));
    }
    QFontDatabase::removeApplicationFont(id);
    return img;
}

QImage generate(const QString &path, const QString &mime)
{
    if (mime == "application/epub+zip") return epubCover(path);
    if (isComic(mime)) return comicCover(path);
    if (isFont(mime)) return fontSample(path);
    if (mime.startsWith("image/")) {
        QImageReader r(path);
        r.setAutoTransform(true);
        QSize s = r.size();
        if (s.isValid() && (s.width() > kSize || s.height() > kSize)) r.setScaledSize(s.scaled(kSize, kSize, Qt::KeepAspectRatio));
        return fit(r.read());
    }
    if (mime == "application/pdf") {
        auto doc = Poppler::Document::load(path);
        if (!doc || doc->isLocked() || doc->numPages() < 1) return {};
        doc->setRenderHint(Poppler::Document::Antialiasing);
        doc->setRenderHint(Poppler::Document::TextAntialiasing);
        auto page = doc->page(0);
        if (!page) return {};
        QSizeF pt = page->pageSizeF();
        double dpi = 72.0 * kSize / std::max(pt.width(), pt.height());
        return fit(page->renderToImage(dpi, dpi));
    }
    if (Office::isOffice(mime)) {
        // never LibreOffice here (a folder of documents would take minutes):
        // the picture the file carries, or the PDF a preview already made
        QImage img = Office::embeddedThumbnail(path);
        if (!img.isNull()) return fit(img.width() > kSize || img.height() > kSize ? img.scaled(kSize, kSize, Qt::KeepAspectRatio, Qt::SmoothTransformation) : img);
        const QString pdf = Office::cachedPdf(path);
        return pdf.isEmpty() ? QImage() : generate(pdf, "application/pdf");
    }
    if (mime.startsWith("video/") || mime.startsWith("audio/")) {
        QTemporaryFile tmp(QDir::tempPath() + "/luna-thumb-XXXXXX.png");
        if (!tmp.open()) return {};
        tmp.close();
        QProcess p;
        p.start("ffmpegthumbnailer", {"-i", path, "-o", tmp.fileName(), "-s", QString::number(kSize), "-c", "png", "-t", "15%"});
        if (!p.waitForFinished(15000) || p.exitCode() != 0) {
            p.kill();
            return {};
        }
        return QImage(tmp.fileName());
    }
    return {};
}
} // namespace

void Thumbs::shutdown()
{
    pool().clear();
    pool().waitForDone(5000);
}

Thumbs &Thumbs::get()
{
    static Thumbs t;
    return t;
}

Thumbs::Thumbs()
{
    m_mem.setMaxCost(96 * 1024);   // ~96 MB of pixmaps
    m_peeks.setMaxCost(4000);      // files, a few short lines each
    // Decoding photos on several threads leaves megabytes freed but still
    // held by glibc's per-thread arenas; hand them back once the batch is over.
    m_trim.setSingleShot(true);
    m_trim.setInterval(2000);
    connect(&m_trim, &QTimer::timeout, this, [this] {
        if (m_pending.isEmpty()) malloc_trim(0);
    });
}

bool Thumbs::canThumb(const QString &mime, qint64 size)
{
    const Settings &s = Settings::get();
    if (mime.startsWith("image/")) return size <= qint64(s.thumbMaxMB) * 1024 * 1024 && mime != "image/x-xcf";
    if (mime == "application/pdf") return s.thumbPdf && size <= qint64(s.thumbMaxMB) * 1024 * 1024;
    if (Office::isOffice(mime)) return s.thumbPdf && size <= qint64(s.thumbMaxMB) * 1024 * 1024;
    if (mime == "application/epub+zip" || isComic(mime) || isFont(mime)) return s.thumbBooks;
    if (mime.startsWith("video/")) return s.thumbVideos;
    if (mime == "audio/mpeg" || mime == "audio/flac" || mime == "audio/mp4" || mime == "audio/x-m4a") return s.thumbVideos;
    return false;
}

bool Thumbs::readsAsText(const QString &mime)
{
    if (mime.startsWith("text/")) return true;
    static const QSet<QString> also = {"application/json", "application/xml", "application/x-yaml", "application/yaml", "application/toml",
                                       "application/javascript", "application/x-shellscript", "application/x-desktop", "application/sql",
                                       "application/x-php", "application/x-perl", "application/x-ruby", "application/x-mswinurl",
                                       "application/x-zerosize", "application/x-subrip", "application/x-pem-key", "application/pgp-keys"};
    return also.contains(mime);
}

QStringList Thumbs::peekLines(const QByteArray &head)
{
    if (head.contains('\0')) return {};   // binary under a text's name
    QStringList lines;
    for (const QString &raw : QString::fromUtf8(head).split('\n')) {
        QString l = raw;
        l.replace('\t', "    ");
        while (!l.isEmpty() && l.back().isSpace()) l.chop(1);
        if (lines.isEmpty() && l.isEmpty()) continue;   // a page starts at its first line
        lines << l.left(64);
        if (lines.size() == 16) break;
    }
    while (!lines.isEmpty() && lines.last().isEmpty()) lines.removeLast();
    return lines;
}

QStringList Thumbs::peek(const QString &path, qint64 mtime)
{
    const QString key = path + '|' + QString::number(mtime);
    if (QStringList *l = m_peeks.object(key)) return *l;
    if (m_peekPending.contains(key)) return {};
    m_peekPending.insert(key);
    QPointer<Thumbs> self(this);
    pool().start([self, path, key] {
        QStringList lines;
        QFile f(path);
        if (f.open(QIODevice::ReadOnly)) lines = peekLines(f.read(2048));
        auto *app = QCoreApplication::instance();
        if (!app) return;
        QMetaObject::invokeMethod(app, [self, path, key, lines] {
            if (!self) return;
            self->m_peekPending.remove(key);
            self->m_peeks.insert(key, new QStringList(lines));
            if (!lines.isEmpty()) emit self->ready(path);
        }, Qt::QueuedConnection);
    });
    return {};
}

QPixmap Thumbs::thumbnail(const QString &path, qint64 mtime, const QString &mime)
{
    const QString key = path + '|' + QString::number(mtime);
    if (QPixmap *p = m_mem.object(key)) return *p;
    {
        QMutexLocker l(&wantedMutex);
        wanted.insert(key, QDateTime::currentMSecsSinceEpoch());
    }
    if (m_pending.contains(key) || m_failed.contains(key)) return m_preview.value(key);
    m_pending.insert(key);
    static std::atomic<int> priority{0};
    const QString hash = hashFor(path);
    QPointer<Thumbs> self(this);
    auto post = [self, path, mtime](const QImage &img, bool final) {
        auto *app = QCoreApplication::instance();
        if (!app) return;
        QMetaObject::invokeMethod(app, [self, path, mtime, img, final] {
            if (self) self->deliver(path, mtime, img, final);
        }, Qt::QueuedConnection);
    };
    pool().start([self, path, mtime, mime, hash, key, post] {
        lowerThreadPriority();
        if (!stillWanted(key)) {   // scrolled away: let a future paint ask again
            post(QImage(), false);
            return;
        }
        // 1) any freedesktop cache size already made by Luna, Nautilus…
        for (const char *dir : {"large", "x-large", "normal"}) {
            const QString cached = cacheDir(dir) + '/' + hash + ".png";
            if (pngMTime(cached) == mtime) {
                QImage img(cached, "png");
                if (!img.isNull()) {
                    post(img, true);
                    return;
                }
            }
        }
        const QString failed = cacheDir("fail/luna-1.0") + '/' + hash + ".png";
        if (pngMTime(failed) == mtime) {   // failed for this very version of the file
            post(QImage(), true);
            return;
        }
        // 2) instant preview from the EXIF thumbnail
        if (mime == "image/jpeg" || mime == "image/tiff" || mime.startsWith("image/x-") ) {
            QImage quick = exifPreview(path);
            if (!quick.isNull()) post(quick, false);
        }
        // 3) the real thumbnail, shown first and cached afterwards
        QImage img = generate(path, mime);
        post(img, true);
        QImage meta = img.isNull() ? QImage(1, 1, QImage::Format_ARGB32) : img;
        meta.setText("Thumb::URI", QString::fromLatin1(QUrl::fromLocalFile(path).toEncoded()));
        meta.setText("Thumb::MTime", QString::number(mtime));
        meta.setText("Software", "Luna");
        const QString dest = img.isNull() ? failed : cacheDir("large") + '/' + hash + ".png";
        QDir().mkpath(QFileInfo(dest).path());
        const QString tmp = dest + ".luna-tmp";
        QImageWriter w(tmp, "png");
        w.setQuality(40);   // light compression: fast to write, still small
        if (w.write(meta)) {
            QFile::setPermissions(tmp, QFile::ReadOwner | QFile::WriteOwner);
            QFile::rename(tmp, dest) || (QFile::remove(dest) && QFile::rename(tmp, dest));
        }
    }, priority++);
    return {};
}

void Thumbs::deliver(const QString &path, qint64 mtime, const QImage &img, bool final)
{
    const QString key = path + '|' + QString::number(mtime);
    if (!final) {
        if (img.isNull()) {   // skipped as stale: allow a new request
            m_pending.remove(key);
            return;
        }
        m_preview.insert(key, QPixmap::fromImage(img));
        emit ready(path);
        return;
    }
    m_pending.remove(key);
    m_preview.remove(key);
    if (m_pending.isEmpty()) m_trim.start();
    {
        QMutexLocker l(&wantedMutex);   // done with it: keep the map small
        wanted.remove(key);
    }
    if (img.isNull()) {
        m_failed.insert(key);
        return;
    }
    auto *px = new QPixmap(QPixmap::fromImage(img));
    m_mem.insert(key, px, std::max(1, int(qint64(px->width()) * px->height() * 4 / 1024)));   // cost in KB
    emit ready(path);
}

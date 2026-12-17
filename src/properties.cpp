#include "properties.h"
#include "i18n.h"
#include "apps.h"
#include "fileops.h"
#include "fsmodel.h"
#include "icons.h"
#include "theme.h"
#include "thumbs.h"
extern "C" {
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/pixdesc.h>
}
#include <exiv2/exiv2.hpp>
#include <QCheckBox>
#include <QComboBox>
#include <QDateTime>
#include <QSet>
#include <QHash>
#include <QDesktopServices>
#include <QDir>
#include <QDirIterator>
#include <QFileInfo>
#include <QFormLayout>
#include <QGridLayout>
#include <QImageReader>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMimeDatabase>
#include <QPushButton>
#include <QRegularExpressionValidator>
#include <QScrollArea>
#include <QStorageInfo>
#include <QTabWidget>
#include <QThreadPool>
#include <QUrl>
#include <QVBoxLayout>
#include <grp.h>
#include <sys/stat.h>
#include <unistd.h>

namespace {

QLabel *value(const QString &t, bool rich = false)
{
    // file names and tags are shown as they are, never read as markup
    auto *l = new QLabel(t);
    l->setTextFormat(rich ? Qt::RichText : Qt::PlainText);
    l->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::LinksAccessibleByMouse);
    l->setWordWrap(true);
    l->setOpenExternalLinks(true);
    return l;
}

QLabel *sectionLabel(const QString &t)
{
    auto *l = new QLabel(t);
    l->setProperty("role", "section");
    l->setContentsMargins(0, 10, 0, 2);
    return l;
}

QString fmtDuration(double ms)
{
    if (ms <= 0) return {};
    qint64 s = qint64(ms / 1000 + 0.5);
    qint64 h = s / 3600, m = (s % 3600) / 60, sec = s % 60;
    return h ? QString("%1:%2:%3").arg(h).arg(m, 2, 10, QChar('0')).arg(sec, 2, 10, QChar('0'))
             : QString("%1:%2").arg(m).arg(sec, 2, 10, QChar('0'));
}

QString fmtBitrate(double bps)
{
    if (bps <= 0) return {};
    if (bps >= 1e6) return QString::number(bps / 1e6, 'f', 1) + " Mb/s";
    return QString::number(qRound(bps / 1000)) + " kb/s";
}

QString dateOf(const QDateTime &d)
{
    if (!d.isValid()) return i18n("desconocida");
    return I18n::locale().toString(d, i18n("dddd, d 'de' MMMM 'de' yyyy, HH:mm:ss"));
}

using Section = QList<QPair<QString, QString>>;
using Sections = QList<QPair<QString, Section>>;

// ---- audio/video facts from FFmpeg (libavformat), image facts from Qt ----

QString tag(AVDictionary *d, const char *key)
{
    const AVDictionaryEntry *e = d ? av_dict_get(d, key, nullptr, 0) : nullptr;   // case-insensitive
    return e ? QString::fromUtf8(e->value).trimmed() : QString();
}

// Short, familiar codec names (FFmpeg's long names are a mouthful).
QString codecName(AVCodecID id, int profile)
{
    static const QHash<int, const char *> names = {
        {AV_CODEC_ID_H264, "H.264 (AVC)"}, {AV_CODEC_ID_HEVC, "H.265 (HEVC)"}, {AV_CODEC_ID_AV1, "AV1"},
        {AV_CODEC_ID_VVC, "H.266 (VVC)"}, {AV_CODEC_ID_VP8, "VP8"}, {AV_CODEC_ID_VP9, "VP9"},
        {AV_CODEC_ID_MPEG4, "MPEG-4 Visual"}, {AV_CODEC_ID_MPEG2VIDEO, "MPEG-2"}, {AV_CODEC_ID_MPEG1VIDEO, "MPEG-1"},
        {AV_CODEC_ID_PRORES, "ProRes"}, {AV_CODEC_ID_THEORA, "Theora"}, {AV_CODEC_ID_MJPEG, "Motion JPEG"},
        {AV_CODEC_ID_AAC, "AAC"}, {AV_CODEC_ID_MP3, "MP3"}, {AV_CODEC_ID_MP2, "MP2"}, {AV_CODEC_ID_FLAC, "FLAC"},
        {AV_CODEC_ID_OPUS, "Opus"}, {AV_CODEC_ID_VORBIS, "Vorbis"}, {AV_CODEC_ID_ALAC, "ALAC"},
        {AV_CODEC_ID_AC3, "AC-3"}, {AV_CODEC_ID_EAC3, "E-AC-3"}, {AV_CODEC_ID_TRUEHD, "Dolby TrueHD"},
        {AV_CODEC_ID_DTS, "DTS"}, {AV_CODEC_ID_WMAV1, "WMA"}, {AV_CODEC_ID_WMAV2, "WMA"},
        {AV_CODEC_ID_WMAPRO, "WMA Pro"}, {AV_CODEC_ID_WMALOSSLESS, "WMA Lossless"}, {AV_CODEC_ID_WAVPACK, "WavPack"},
        {AV_CODEC_ID_APE, "Monkey's Audio"}, {AV_CODEC_ID_AMR_NB, "AMR"}, {AV_CODEC_ID_SUBRIP, "SubRip"},
        {AV_CODEC_ID_ASS, "ASS"}, {AV_CODEC_ID_HDMV_PGS_SUBTITLE, "PGS"}, {AV_CODEC_ID_MOV_TEXT, "MP4 Timed Text"},
        {AV_CODEC_ID_DVD_SUBTITLE, "VobSub"}, {AV_CODEC_ID_WEBVTT, "WebVTT"}};
    QString name;
    if (const char *n = names.value(id)) {
        name = QString::fromLatin1(n);
    } else if (const AVCodecDescriptor *d = avcodec_descriptor_get(id)) {
        name = QString::fromLatin1(d->name);
        name = name.startsWith("pcm_") ? QStringLiteral("PCM") : name.toUpper();
    }
    if (name != "PCM")
        if (const char *p = avcodec_profile_name(id, profile)) name += " · " + QString::fromLatin1(p);
    return name;
}

QString containerName(const AVInputFormat *f, const QString &path)
{
    const QString n = QString::fromLatin1(f->name);
    const QString ext = QFileInfo(path).suffix().toLower();
    if (n.startsWith("mov,")) return ext == "mov" ? "QuickTime" : ext == "3gp" ? "3GP" : "MPEG-4";
    if (n.startsWith("matroska")) return ext == "webm" ? "WebM" : "Matroska";
    static const QHash<QString, const char *> names = {
        {"mp3", "MP3"}, {"flac", "FLAC"}, {"ogg", "Ogg"}, {"wav", "WAV"}, {"asf", "ASF (Windows Media)"},
        {"avi", "AVI"}, {"mpegts", "MPEG-TS"}, {"mpeg", "MPEG-PS"}, {"aac", "ADTS (AAC)"}, {"flv", "Flash Video"},
        {"aiff", "AIFF"}, {"ape", "Monkey's Audio"}, {"wv", "WavPack"}, {"amr", "AMR"}, {"dsf", "DSD (DSF)"}};
    if (const char *c = names.value(n)) return QString::fromLatin1(c);
    return f->long_name ? QString::fromUtf8(f->long_name) : n;
}

// "spa" → "español"; "und" or nothing → empty
QString languageName(const QString &code)
{
    if (code.isEmpty() || code == "und") return {};
    const QLocale::Language l = QLocale::codeToLanguage(code, QLocale::AnyLanguageCode);
    if (l == QLocale::AnyLanguage || l == QLocale::C) return code;
    // CLDR names some languages after their default country ("American
    // English", "español de España"); the World variant avoids it for most.
    if (l == QLocale::Spanish) return QStringLiteral("español");
    return QLocale(l, QLocale::World).nativeLanguageName();
}

double msOf(int64_t v, AVRational tb) { return v == AV_NOPTS_VALUE || v <= 0 ? 0 : v * av_q2d(tb) * 1000; }

Sections imageSections(const QString &path)
{
    Sections out;
    QImageReader r(path);
    if (!r.canRead()) return out;
    Section im;
    auto add = [&](const QString &label, const QString &v) {
        if (!v.isEmpty()) im << qMakePair(label, v);
    };
    add(i18n("Formato"), QString::fromLatin1(r.format()).toUpper());
    const QSize sz = r.size();
    if (sz.isValid()) add(i18n("Dimensiones"), QString::number(sz.width()) + QString::fromUtf8(" × ") + QString::number(sz.height()) + i18n(" píxeles"));
    if (r.supportsAnimation() && r.imageCount() > 1) add(i18n("Fotogramas"), QString::number(r.imageCount()));
    if (!im.isEmpty()) out << qMakePair(i18n("Imagen"), im);
    return out;
}

Sections avSections(const QString &path)
{
    Sections out;
    AVFormatContext *fc = avformat_alloc_context();
    if (!fc) return out;
    // Headers say almost everything; only MPEG-TS, raw ADTS and the like need
    // a few packets decoded. Keep that bounded on slow (SFTP) files.
    fc->probesize = 2 << 20;
    fc->max_analyze_duration = 2 * AV_TIME_BASE;
    if (avformat_open_input(&fc, QFile::encodeName(path).constData(), nullptr, nullptr) < 0) return out;   // frees fc
    struct Closer {
        AVFormatContext **fc;
        ~Closer() { avformat_close_input(fc); }
    } closer{&fc};
    if (avformat_find_stream_info(fc, nullptr) < 0) return out;

    auto add = [](Section &s, const QString &label, const QString &v) {
        if (!v.isEmpty()) s << qMakePair(label, v);
    };
    QList<AVStream *> video, audio, subs;
    for (unsigned i = 0; i < fc->nb_streams; ++i) {
        AVStream *st = fc->streams[i];
        switch (st->codecpar->codec_type) {
        case AVMEDIA_TYPE_VIDEO:
            if (!(st->disposition & AV_DISPOSITION_ATTACHED_PIC)) video << st;   // album covers are not video
            break;
        case AVMEDIA_TYPE_AUDIO: audio << st; break;
        case AVMEDIA_TYPE_SUBTITLE: subs << st; break;
        default: break;
        }
    }
    // Ogg (Vorbis, Opus, FLAC) keeps the tags on the audio stream, not the container.
    auto meta = [&](const char *key) {
        QString v = tag(fc->metadata, key);
        if (v.isEmpty() && !audio.isEmpty()) v = tag(audio[0]->metadata, key);
        return v;
    };

    Section g;
    add(g, i18n("Título"), meta("title"));
    add(g, i18n("Artista"), meta("artist"));
    add(g, i18n("Álbum"), meta("album"));
    add(g, i18n("Artista del álbum"), meta("album_artist"));
    QString track = meta("track"), total = meta("tracktotal");
    if (total.isEmpty()) total = meta("totaltracks");
    if (track.contains('/')) {   // ID3/MP4: "3/12"
        total = track.section('/', 1).trimmed();
        track = track.section('/', 0, 0).trimmed();
    }
    if (!track.isEmpty() && !total.isEmpty() && total != "0") track += i18n(" de ") + total;
    add(g, i18n("Pista"), track);
    add(g, i18n("Género"), meta("genre"));
    if (video.isEmpty()) {
        QString year = meta("date");
        if (year.isEmpty()) year = meta("year");
        add(g, i18n("Año"), year);
    }
    add(g, i18n("Compositor"), meta("composer"));
    add(g, i18n("Contenedor"), containerName(fc->iformat, path));
    add(g, i18n("Duración"), fmtDuration(fc->duration > 0 ? fc->duration / 1000.0 : 0));
    add(g, i18n("Tasa de bits total"), fmtBitrate(double(fc->bit_rate)));
    if (!video.isEmpty()) {
        const QDateTime made = QDateTime::fromString(meta("creation_time"), Qt::ISODateWithMs);
        if (made.isValid() && made.date().year() > 1970)
            add(g, i18n("Fecha de codificación"), I18n::locale().toString(made.toLocalTime(), i18n("d 'de' MMMM 'de' yyyy, HH:mm:ss")));
    }
    QString app = meta("encoder");
    if (app.isEmpty()) app = meta("encoded_by");
    add(g, i18n("Aplicación"), app);
    add(g, i18n("Comentario"), meta("comment"));
    if (!g.isEmpty()) out << qMakePair(i18n("General"), g);

    auto bitrate = [](AVStream *st) -> double {
        if (st->codecpar->bit_rate > 0) return double(st->codecpar->bit_rate);
        return tag(st->metadata, "BPS").toDouble();   // Matroska writes it as a tag
    };
    for (int i = 0; i < video.size(); ++i) {
        AVStream *st = video[i];
        const AVCodecParameters *p = st->codecpar;
        Section v;
        add(v, i18n("Códec"), codecName(p->codec_id, p->profile));
        if (p->width > 0 && p->height > 0) {
            add(v, i18n("Resolución"), QString::number(p->width) + QString::fromUtf8(" × ") + QString::number(p->height));
            AVRational sar = av_guess_sample_aspect_ratio(fc, st, nullptr);
            if (sar.num <= 0 || sar.den <= 0) sar = {1, 1};
            int num = 0, den = 0;
            av_reduce(&num, &den, int64_t(p->width) * sar.num, int64_t(p->height) * sar.den, 1 << 16);
            // 1920×804 is "2.39:1", not "160:67"
            add(v, i18n("Relación de aspecto"), den > 16 ? QString::number(double(num) / den, 'f', 2) + ":1" : QString("%1:%2").arg(num).arg(den));
        }
        const AVRational fr = av_guess_frame_rate(fc, st, nullptr);
        if (fr.num > 0 && fr.den > 0) add(v, i18n("Fotogramas por segundo"), QString::number(av_q2d(fr), 'g', 5));
        add(v, i18n("Tasa de bits"), fmtBitrate(bitrate(st)));
        int depth = p->bits_per_raw_sample;
        if (const AVPixFmtDescriptor *d = av_pix_fmt_desc_get(AVPixelFormat(p->format))) depth = d->comp[0].depth;
        if (depth > 0) add(v, i18n("Profundidad de color"), QString::number(depth) + " bits");
        QString hdr = p->color_trc == AVCOL_TRC_SMPTE2084 ? QStringLiteral("HDR10 (PQ)")
                    : p->color_trc == AVCOL_TRC_ARIB_STD_B67 ? QStringLiteral("HLG") : QString();
        if (av_packet_side_data_get(p->coded_side_data, p->nb_coded_side_data, AV_PKT_DATA_DOVI_CONF))
            hdr = hdr.isEmpty() ? QStringLiteral("Dolby Vision") : "Dolby Vision, " + hdr;
        add(v, "HDR", hdr);
        add(v, i18n("Duración"), fmtDuration(msOf(st->duration, st->time_base)));
        if (!v.isEmpty()) out << qMakePair(video.size() > 1 ? i18n("Vídeo %1").arg(i + 1) : i18n("Vídeo"), v);
    }
    for (int i = 0; i < audio.size(); ++i) {
        AVStream *st = audio[i];
        const AVCodecParameters *p = st->codecpar;
        Section a;
        add(a, i18n("Códec"), codecName(p->codec_id, p->profile));
        const int ch = p->ch_layout.nb_channels;
        if (ch > 0) add(a, i18n("Canales"), ch == 1 ? i18n("1 (mono)") : ch == 2 ? i18n("2 (estéreo)") : QString::number(ch));
        if (p->sample_rate > 0) add(a, i18n("Frecuencia de muestreo"), QString::number(p->sample_rate / 1000.0, 'g', 4) + " kHz");
        double br = bitrate(st);
        if (br <= 0 && audio.size() == 1 && video.isEmpty()) br = double(fc->bit_rate);   // FLAC, Ogg…: the file's rate
        add(a, i18n("Tasa de bits"), fmtBitrate(br));
        int depth = p->bits_per_raw_sample;
        const AVCodecDescriptor *d = avcodec_descriptor_get(p->codec_id);
        if (depth <= 0 && d && (d->props & AV_CODEC_PROP_LOSSLESS)) depth = p->bits_per_coded_sample;   // PCM
        if (depth > 0) add(a, i18n("Profundidad"), QString::number(depth) + " bits");
        add(a, i18n("Idioma"), languageName(tag(st->metadata, "language")));
        if (!a.isEmpty()) out << qMakePair(audio.size() > 1 ? i18n("Audio %1").arg(i + 1) : i18n("Audio"), a);
    }
    if (!subs.isEmpty()) {
        Section t;
        QStringList langs;
        for (AVStream *st : subs) {
            const QString l = languageName(tag(st->metadata, "language"));
            langs << (l.isEmpty() ? codecName(st->codecpar->codec_id, AV_PROFILE_UNKNOWN) : l);
        }
        add(t, i18n("Pistas"), langs.join(", "));
        out << qMakePair(i18n("Subtítulos"), t);
    }
    return out;
}

Sections mediaSections(const QString &path, bool image)
{
    return image ? imageSections(path) : avSections(path);
}

Sections exifSections(const QString &path)
{
    Sections out;
    try {
        auto image = Exiv2::ImageFactory::open(QFile::encodeName(path).toStdString());
        if (!image) return out;
        image->readMetadata();
        Exiv2::ExifData &ex = image->exifData();
        if (ex.empty()) return out;
        auto get = [&](const char *key) -> QString {
            auto it = ex.findKey(Exiv2::ExifKey(key));
            if (it == ex.end()) return {};
            return QString::fromStdString(it->print(&ex)).trimmed();
        };
        Section cam, shot, gps;
        auto add = [](Section &s, const QString &label, const QString &v) {
            if (!v.isEmpty() && v != "(0)") s << qMakePair(label, v);
        };
        QString make = get("Exif.Image.Make"), model = get("Exif.Image.Model");
        if (!model.isEmpty() && !model.startsWith(make, Qt::CaseInsensitive)) model = make + " " + model;
        add(cam, i18n("Cámara"), model.isEmpty() ? make : model);
        add(cam, i18n("Objetivo"), get("Exif.Photo.LensModel"));
        add(cam, "Software", get("Exif.Image.Software"));
        QDateTime taken = QDateTime::fromString(get("Exif.Photo.DateTimeOriginal"), "yyyy:MM:dd HH:mm:ss");
        add(shot, i18n("Fecha de la foto"), taken.isValid() ? I18n::locale().toString(taken, i18n("d 'de' MMMM 'de' yyyy, HH:mm:ss")) : get("Exif.Photo.DateTimeOriginal"));
        add(shot, i18n("Exposición"), get("Exif.Photo.ExposureTime"));
        add(shot, i18n("Apertura"), get("Exif.Photo.FNumber"));
        add(shot, "ISO", get("Exif.Photo.ISOSpeedRatings"));
        add(shot, i18n("Distancia focal"), get("Exif.Photo.FocalLength"));
        add(shot, i18n("Focal equivalente 35 mm"), get("Exif.Photo.FocalLengthIn35mmFilm"));
        add(shot, i18n("Flash"), get("Exif.Photo.Flash"));
        add(shot, i18n("Balance de blancos"), get("Exif.Photo.WhiteBalance"));
        static const QHash<QString, QString> orient = {
            {"top, left", i18n("normal")}, {"top, right", i18n("volteada en horizontal")},
            {"bottom, right", i18n("girada 180°")}, {"bottom, left", i18n("volteada en vertical")},
            {"left, top", i18n("traspuesta")}, {"right, top", i18n("girada 90° (vertical)")},
            {"right, bottom", i18n("transversa")}, {"left, bottom", i18n("girada 270° (vertical)")}};
        const QString o = get("Exif.Image.Orientation");
        add(shot, i18n("Orientación"), orient.value(o, o));
        auto coord = [&](const char *key, const char *refKey) -> double {
            auto it = ex.findKey(Exiv2::ExifKey(key));
            if (it == ex.end() || it->count() < 3) return NAN;
            double v = it->toFloat(0) + it->toFloat(1) / 60.0 + it->toFloat(2) / 3600.0;
            auto r = ex.findKey(Exiv2::ExifKey(refKey));
            if (r != ex.end()) {
                std::string ref = r->toString();
                if (ref == "S" || ref == "W") v = -v;
            }
            return v;
        };
        double lat = coord("Exif.GPSInfo.GPSLatitude", "Exif.GPSInfo.GPSLatitudeRef");
        double lon = coord("Exif.GPSInfo.GPSLongitude", "Exif.GPSInfo.GPSLongitudeRef");
        if (std::isfinite(lat) && std::isfinite(lon)) {
            const QString ll = QString("%1, %2").arg(lat, 0, 'f', 6).arg(lon, 0, 'f', 6);
            add(gps, i18n("Coordenadas"), QString("<a href=\"https://www.openstreetmap.org/?mlat=%1&mlon=%2#map=16/%1/%2\">%3</a>")
                                        .arg(lat, 0, 'f', 6).arg(lon, 0, 'f', 6).arg(ll));
            add(gps, i18n("Altitud"), get("Exif.GPSInfo.GPSAltitude"));
        }
        if (!cam.isEmpty()) out << qMakePair(i18n("Cámara"), cam);
        if (!shot.isEmpty()) out << qMakePair(i18n("Toma"), shot);
        if (!gps.isEmpty()) out << qMakePair(i18n("Ubicación"), gps);
    } catch (const std::exception &) {
    }
    return out;
}

} // namespace

QList<QPair<QString, QList<QPair<QString, QString>>>> mediaDetails(const QString &path, bool image)
{
    return mediaSections(path, image);
}

QString mediaBrief(const QString &path, const QString &mime)
{
    const QString times = QString::fromUtf8(" × ");
    if (mime.startsWith("image/")) {
        QImageReader r(path);
        QSize sz = r.size();   // from the header, nothing is decoded
        if (!sz.isValid()) return {};
        if (r.transformation() & QImageIOHandler::TransformationRotate90) sz.transpose();   // a photo taken upright
        return QString::number(sz.width()) + times + QString::number(sz.height());
    }
    const bool video = mime.startsWith("video/");
    if (!video && !mime.startsWith("audio/")) return {};
    // the first video's resolution, or the first audio's bit rate; then how long it lasts
    const QString section = video ? i18n("Vídeo") : i18n("Audio"), label = video ? i18n("Resolución") : i18n("Tasa de bits");
    QString main, length;
    for (const auto &sec : mediaSections(path, false)) {
        if (sec.first == i18n("General"))
            for (const auto &row : sec.second)
                if (row.first == i18n("Duración")) length = row.second;
        if (!main.isEmpty() || (sec.first != section && sec.first != (video ? i18n("Vídeo %1") : i18n("Audio %1")).arg(1))) continue;
        for (const auto &row : sec.second)
            if (row.first == label) main = row.second;
    }
    if (main.isEmpty()) return length;
    return length.isEmpty() ? main : main + QString::fromUtf8(" · ") + length;
}

QString photoRange(const QStringList &paths)
{
    QDate first, last;
    for (const QString &p : paths) {
        QDate d;
        try {   // when it was taken; the file's date if the camera didn't say
            auto image = Exiv2::ImageFactory::open(QFile::encodeName(p).toStdString());
            if (image) {
                image->readMetadata();
                Exiv2::ExifData &ex = image->exifData();
                for (const char *key : {"Exif.Photo.DateTimeOriginal", "Exif.Image.DateTime"}) {
                    auto it = ex.findKey(Exiv2::ExifKey(key));
                    if (it == ex.end()) continue;
                    d = QDateTime::fromString(QString::fromStdString(it->toString()), "yyyy:MM:dd HH:mm:ss").date();
                    if (d.isValid()) break;
                }
            }
        } catch (const std::exception &) {
        }
        if (!d.isValid()) d = QFileInfo(p).lastModified().date();
        if (!d.isValid()) continue;
        if (!first.isValid() || d < first) first = d;
        if (!last.isValid() || d > last) last = d;
    }
    if (!first.isValid()) return {};
    const QLocale loc = I18n::locale();
    const QString fmt = i18n("d MMM yyyy");
    if (first == last) return i18n("todas del %1").arg(loc.toString(first, fmt));
    return i18n("del %1 al %2").arg(loc.toString(first, fmt), loc.toString(last, fmt));
}

QList<QPair<QString, QString>> mediaSummary(const QString &path)
{
    static const QStringList keep = {i18n("Título"), i18n("Artista"), i18n("Álbum"), i18n("Duración"),
                                     i18n("Resolución"), i18n("Códec"), i18n("Fotogramas por segundo"), i18n("Canales"),
                                     i18n("Frecuencia de muestreo"), i18n("Tasa de bits")};
    QList<QPair<QString, QString>> out;
    QSet<QString> seen;
    for (const auto &section : mediaSections(path, false))
        for (const auto &kv : section.second)
            if (keep.contains(kv.first) && !seen.contains(kv.first)) {   // first stream wins (video before audio)
                seen.insert(kv.first);
                out << kv;
            }
    return out;
}

PropertiesDialog::PropertiesDialog(const QStringList &paths, QWidget *parent) : QDialog(parent), m_paths(paths)
{
    setAttribute(Qt::WA_DeleteOnClose);
    m_single = paths.size() == 1;
    m_isDir = m_single && QFileInfo(paths[0]).isDir();
    setWindowTitle(m_single ? i18n("Propiedades de «%1»").arg(QFileInfo(paths[0]).fileName())
                            : i18n("Propiedades de %1 elementos").arg(paths.size()));
    resize(500, 600);
    auto *v = new QVBoxLayout(this);
    auto *tabs = new QTabWidget;
    tabs->addTab(generalTab(), i18n("General"));
    tabs->addTab(permissionsTab(), i18n("Permisos"));
    if (m_single && !m_isDir) {
        const QString mime = QMimeDatabase().mimeTypeForFile(paths[0]).name();
        if (mime.startsWith("image/") || mime.startsWith("video/") || mime.startsWith("audio/"))
            tabs->addTab(metadataTab(), i18n("Metadatos"));
        tabs->addTab(openWithTab(), i18n("Abrir con"));
    }
    v->addWidget(tabs);
    auto *close = new QPushButton(i18n("Cerrar"));
    connect(close, &QPushButton::clicked, this, &QDialog::close);
    auto *row = new QHBoxLayout;
    row->addStretch();
    row->addWidget(close);
    v->addLayout(row);
}

QWidget *PropertiesDialog::generalTab()
{
    auto *w = new QWidget;
    auto *v = new QVBoxLayout(w);
    auto *top = new QHBoxLayout;
    auto *icon = new QLabel;
    const QString first = m_paths[0];
    bool ok;
    FileEntry e = FsModel::statPath(first, &ok);
    QIcon ic = e.isDir ? Icons::get().forFolder(first) : Icons::get().forEntry(e, first);
    QPixmap px;
    if (m_single && !e.isDir && Thumbs::canThumb(e.mime, e.size)) px = Thumbs::get().thumbnail(first, e.mtime, e.mime);
    icon->setPixmap(px.isNull() ? ic.pixmap(64, 64) : px.scaled(96, 96, Qt::KeepAspectRatio, Qt::SmoothTransformation));
    top->addWidget(icon);
    auto *nameCol = new QVBoxLayout;
    if (m_single) {
        auto *name = new QLineEdit(QFileInfo(first).fileName());
        QFont f = name->font();
        f.setPointSizeF(f.pointSizeF() * 1.15);
        name->setFont(f);
        connect(name, &QLineEdit::editingFinished, this, [this, name] {
            const QString n = name->text().trimmed();
            QFileInfo fi(m_paths[0]);
            if (n.isEmpty() || n == fi.fileName() || n.contains('/')) return;
            const QString np = fi.absolutePath() + '/' + n;
            if (FileOps::renameNoReplace(m_paths[0], np)) {
                m_paths[0] = np;
                setWindowTitle(i18n("Propiedades de «%1»").arg(n));
            } else {
                name->setText(fi.fileName());
            }
        });
        nameCol->addWidget(name);
        nameCol->addWidget(value(FsModel::mimeComment(e.mime) + "  ·  " + e.mime));
    } else {
        nameCol->addWidget(value(i18n("<b>%1 elementos</b>").arg(m_paths.size()), true));
    }
    top->addLayout(nameCol, 1);
    v->addLayout(top);

    auto *form = new QFormLayout;
    form->setLabelAlignment(Qt::AlignRight);
    form->setHorizontalSpacing(14);
    m_size = value(i18n("calculando…"));
    form->addRow(i18n("Tamaño:"), m_size);
    // Recursive size in the background
    QPointer<QLabel> sizeLabel = m_size;
    const QStringList paths = m_paths;
    QThreadPool::globalInstance()->start([sizeLabel, paths] {
        qint64 bytes = 0;
        int files = 0, dirs = 0;
        for (const QString &p : paths) {
            QFileInfo fi(p);
            if (fi.isDir() && !fi.isSymLink()) {
                ++dirs;
                QDirIterator it(p, QDir::AllEntries | QDir::NoDotAndDotDot | QDir::Hidden | QDir::System, QDirIterator::Subdirectories);
                while (it.hasNext()) {
                    it.next();
                    QFileInfo f = it.fileInfo();
                    if (f.isDir() && !f.isSymLink()) ++dirs;
                    else {
                        ++files;
                        if (!f.isSymLink()) bytes += f.size();
                    }
                    if (!sizeLabel) return;
                }
            } else {
                ++files;
                bytes += fi.isSymLink() ? 0 : fi.size();
            }
        }
        QString t = FsModel::formatSize(bytes) + QString::fromUtf8("  (%1 bytes)").arg(I18n::locale().toString(bytes));
        if (dirs) t += i18n("\n%1 archivos, %2 carpetas").arg(files).arg(dirs - (paths.size() == 1 ? 1 : 0));
        QMetaObject::invokeMethod(qApp, [sizeLabel, t] {
            if (sizeLabel) sizeLabel->setText(t);
        });
    });
    if (m_single) {
        QFileInfo fi(first);
        auto *loc = value(QString("<a href=\"%1\">%2</a>").arg(QUrl::fromLocalFile(fi.absolutePath()).toString(), fi.absolutePath().toHtmlEscaped()), true);
        loc->setOpenExternalLinks(false);
        connect(loc, &QLabel::linkActivated, this, [](const QString &u) { QDesktopServices::openUrl(QUrl(u)); });
        form->addRow(i18n("Ubicación:"), loc);
        if (fi.isSymLink()) form->addRow(i18n("Enlace a:"), value(fi.symLinkTarget()));
        if (first.startsWith(FileOps::trashFiles())) form->addRow(i18n("Ubicación original:"), value(FileOps::originalPath(first)));
        form->addRow(i18n("Creado:"), value(dateOf(fi.birthTime())));
        form->addRow(i18n("Modificado:"), value(dateOf(fi.lastModified())));
        form->addRow(i18n("Último acceso:"), value(dateOf(fi.lastRead())));
        if (!fi.isDir() && QString(e.mime).startsWith("image/")) {
            QImageReader r(first);
            QSize s = r.size();
            if (s.isValid()) form->addRow(i18n("Dimensiones:"), value(i18n("%1 × %2 píxeles").arg(s.width()).arg(s.height())));
        }
    }
    QStorageInfo si(QFileInfo(first).absolutePath());
    if (si.isValid())
        form->addRow(i18n("Espacio libre:"),
                     value(i18n("%1 de %2 en %3").arg(FsModel::formatSize(si.bytesAvailable()), FsModel::formatSize(si.bytesTotal()),
                                                                    si.displayName())));
    v->addLayout(form);
    v->addStretch();
    return w;
}

QWidget *PropertiesDialog::permissionsTab()
{
    auto *w = new QWidget;
    auto *v = new QVBoxLayout(w);
    bool ok;
    FileEntry e = FsModel::statPath(m_paths[0], &ok);
    const bool owner = e.uid == getuid() || getuid() == 0;
    auto *form = new QFormLayout;
    form->addRow(i18n("Propietario:"), value(FsModel::userName(e.uid)));
    m_group = new QComboBox;
    // Groups the user belongs to (the only ones chgrp allows)
    gid_t groups[128];
    int n = getgroups(128, groups);
    QList<gid_t> gl(groups, groups + std::max(0, n));
    if (!gl.contains(e.gid)) gl.prepend(e.gid);
    for (gid_t g : gl) m_group->addItem(FsModel::groupName(g), uint(g));
    m_group->setCurrentIndex(m_group->findData(uint(e.gid)));
    m_group->setEnabled(owner);
    connect(m_group, &QComboBox::currentIndexChanged, this, [this] {
        if (m_updating) return;
        gid_t g = m_group->currentData().toUInt();
        for (const QString &p : m_paths) chown(QFile::encodeName(p).constData(), uid_t(-1), g);
    });
    form->addRow(i18n("Grupo:"), m_group);
    v->addLayout(form);

    auto *grid = new QGridLayout;
    grid->setHorizontalSpacing(18);
    const bool dir = m_isDir;
    grid->addWidget(new QLabel(i18n("<b>Lectura</b>")), 0, 1, Qt::AlignCenter);
    grid->addWidget(new QLabel(i18n("<b>Escritura</b>")), 0, 2, Qt::AlignCenter);
    grid->addWidget(new QLabel(dir ? i18n("<b>Acceso</b>") : i18n("<b>Ejecución</b>")), 0, 3, Qt::AlignCenter);
    const char *who[] = {I18N_NOOP("Propietario"), I18N_NOOP("Grupo"), I18N_NOOP("Otros")};
    for (int r = 0; r < 3; ++r) {
        grid->addWidget(new QLabel(i18n(who[r])), r + 1, 0);
        for (int c = 0; c < 3; ++c) {
            auto *cb = new QCheckBox;
            cb->setEnabled(owner);
            m_bits[r][c] = cb;
            const quint32 bit = 0400u >> (r * 3 + c);
            connect(cb, &QCheckBox::toggled, this, [this, bit](bool on) {
                if (!m_updating) applyMode(on ? bit : 0, on ? 0 : bit);
            });
            grid->addWidget(cb, r + 1, c + 1, Qt::AlignCenter);
        }
    }
    v->addSpacing(8);
    v->addLayout(grid);

    if (!dir) {
        m_exec = new QCheckBox(i18n("Permitir ejecutar el archivo como un programa"));
        m_exec->setEnabled(owner);
        connect(m_exec, &QCheckBox::toggled, this, [this](bool on) {
            if (m_updating) return;
            // x wherever r is set (like chmod +x respecting umask-ish reading rights)
            bool ok;
            quint32 mode = FsModel::statPath(m_paths[0], &ok).mode;
            quint32 x = ((mode & 0444) >> 2) | 0100;
            applyMode(on ? x : 0, on ? 0 : 0111);
        });
        v->addWidget(m_exec);
    }
    v->addWidget(sectionLabel(i18n("Especiales")));
    m_suid = new QCheckBox(i18n("Establecer UID (setuid)"));
    m_sgid = new QCheckBox(i18n("Establecer GID (setgid)"));
    m_sticky = new QCheckBox(i18n("Bit pegajoso (sticky): solo el dueño puede borrar"));
    for (auto [cb, bit] : {std::pair{m_suid, quint32(S_ISUID)}, std::pair{m_sgid, quint32(S_ISGID)}, std::pair{m_sticky, quint32(S_ISVTX)}}) {
        cb->setEnabled(owner);
        connect(cb, &QCheckBox::toggled, this, [this, bit = bit](bool on) {
            if (!m_updating) applyMode(on ? bit : 0, on ? 0 : bit);
        });
        v->addWidget(cb);
    }
    auto *octRow = new QHBoxLayout;
    octRow->addWidget(new QLabel(i18n("Valor octal:")));
    m_octal = new QLineEdit;
    m_octal->setMaximumWidth(80);
    m_octal->setFont(QFont(Theme::get().mono));
    m_octal->setValidator(new QRegularExpressionValidator(QRegularExpression("[0-7]{3,4}"), m_octal));
    m_octal->setEnabled(owner);
    connect(m_octal, &QLineEdit::editingFinished, this, [this] {
        if (!m_octal->isModified()) return;   // only passing through: with several files it would copy the first one's
        m_octal->setModified(false);
        bool ok;
        quint32 m = m_octal->text().toUInt(&ok, 8);
        if (ok) applyMode(m, 07777 & ~m);
    });
    octRow->addWidget(m_octal);
    octRow->addStretch();
    v->addSpacing(6);
    v->addLayout(octRow);
    if (dir) {
        m_recursive = new QCheckBox(i18n("Aplicar también a todo lo que contiene\n(a los archivos no se les añade ejecución)"));
        m_recursive->setEnabled(owner);
        v->addWidget(m_recursive);
    }
    if (!owner) {
        auto *l = new QLabel(i18n("Solo el propietario puede cambiar los permisos."));
        l->setProperty("role", "dim");
        v->addWidget(l);
    }
    v->addStretch();
    loadPermissions();
    return w;
}

void PropertiesDialog::loadPermissions()
{
    bool ok;
    quint32 mode = FsModel::statPath(m_paths[0], &ok).mode;
    m_updating = true;
    for (int r = 0; r < 3; ++r)
        for (int c = 0; c < 3; ++c) m_bits[r][c]->setChecked(mode & (0400u >> (r * 3 + c)));
    if (m_exec) m_exec->setChecked(mode & 0100);
    m_suid->setChecked(mode & S_ISUID);
    m_sgid->setChecked(mode & S_ISGID);
    m_sticky->setChecked(mode & S_ISVTX);
    m_octal->setText(QString("%1").arg(mode & 07777, 4, 8, QChar('0')));
    m_updating = false;
}

void PropertiesDialog::applyMode(quint32 set, quint32 clear)
{
    auto apply = [&](const QString &p, bool isFile) {
        struct stat st;
        if (lstat(QFile::encodeName(p).constData(), &st) != 0 || S_ISLNK(st.st_mode)) return;
        quint32 s = set, c = clear;
        if (isFile) s &= ~quint32(0111);   // never make contained files executable
        chmod(QFile::encodeName(p).constData(), ((st.st_mode & 07777) | s) & ~c);
    };
    for (const QString &p : m_paths) {
        apply(p, false);
        if (m_recursive && m_recursive->isChecked() && QFileInfo(p).isDir()) {
            QDirIterator it(p, QDir::AllEntries | QDir::NoDotAndDotDot | QDir::Hidden | QDir::System, QDirIterator::Subdirectories);
            while (it.hasNext()) {
                it.next();
                apply(it.filePath(), !it.fileInfo().isDir());
            }
        }
    }
    loadPermissions();
}

QWidget *PropertiesDialog::metadataTab()
{
    auto *scroll = new QScrollArea;
    scroll->setWidgetResizable(true);
    auto *w = new QWidget;
    auto *v = new QVBoxLayout(w);
    auto *wait = new QLabel(i18n("Leyendo metadatos…"));
    wait->setProperty("role", "dim");
    v->addWidget(wait);
    v->addStretch();
    scroll->setWidget(w);
    QPointer<QWidget> target = w;
    const QString path = m_paths[0];
    const bool image = QMimeDatabase().mimeTypeForFile(path).name().startsWith("image/");
    QThreadPool::globalInstance()->start([target, path, image] {
        Sections s = mediaSections(path, image);
        if (image) s += exifSections(path);
        QMetaObject::invokeMethod(qApp, [target, s] {
            if (!target) return;
            auto *v = static_cast<QVBoxLayout *>(target->layout());
            while (QLayoutItem *it = v->takeAt(0)) {
                delete it->widget();
                delete it;
            }
            if (s.isEmpty()) {
                auto *l = new QLabel(i18n("Este archivo no tiene metadatos legibles."));
                l->setProperty("role", "dim");
                v->addWidget(l);
            }
            for (const auto &sec : s) {
                v->addWidget(sectionLabel(sec.first));
                auto *form = new QFormLayout;
                form->setLabelAlignment(Qt::AlignRight);
                form->setHorizontalSpacing(14);
                for (const auto &kv : sec.second) form->addRow(kv.first + ":", value(kv.second, kv.first == i18n("Coordenadas")));   // our map link
                v->addLayout(form);
            }
            v->addStretch();
        });
    });
    return scroll;
}

QWidget *PropertiesDialog::openWithTab()
{
    auto *w = new QWidget;
    auto *v = new QVBoxLayout(w);
    const QString mime = QMimeDatabase().mimeTypeForFile(m_paths[0]).name();
    auto *info = new QLabel(i18n("Aplicación predeterminada para «%1» (%2):").arg(FsModel::mimeComment(mime), mime));
    info->setWordWrap(true);
    v->addWidget(info);
    auto *list = new QListWidget;
    list->setIconSize(QSize(26, 26));
    const QString def = Apps::get().defaultFor(mime);
    for (const AppInfo *a : Apps::get().forMime(mime)) {
        auto *it = new QListWidgetItem(Icons::get().app(a->icon), a->name + (a->id == def ? i18n("  ✓ predeterminada") : QString()));
        it->setData(Qt::UserRole, a->id);
        list->addItem(it);
        if (a->id == def) list->setCurrentItem(it);
    }
    v->addWidget(list, 1);
    auto *row = new QHBoxLayout;
    auto *other = new QPushButton(i18n("Otra aplicación…"));
    auto *set = new QPushButton(i18n("Establecer como predeterminada"));
    set->setProperty("role", "primary");
    row->addWidget(other);
    row->addStretch();
    row->addWidget(set);
    v->addLayout(row);
    auto refill = [list, mime] {
        const QString d = Apps::get().defaultFor(mime);
        for (int i = 0; i < list->count(); ++i) {
            auto *it = list->item(i);
            const AppInfo *a = Apps::get().byId(it->data(Qt::UserRole).toString());
            if (a) it->setText(a->name + (a->id == d ? i18n("  ✓ predeterminada") : QString()));
        }
    };
    connect(set, &QPushButton::clicked, this, [list, mime, refill] {
        if (auto *it = list->currentItem()) {
            Apps::get().setDefault(mime, it->data(Qt::UserRole).toString());
            refill();
        }
    });
    connect(other, &QPushButton::clicked, this, [this, list, mime] {
        OpenWithDialog d(m_paths, this);
        if (d.exec() != QDialog::Accepted) return;
        Apps::get().setDefault(mime, d.chosen());
        const AppInfo *a = Apps::get().byId(d.chosen());
        if (!a) return;
        bool found = false;
        for (int i = 0; i < list->count(); ++i) found |= list->item(i)->data(Qt::UserRole).toString() == a->id;
        if (!found) {
            auto *it = new QListWidgetItem(Icons::get().app(a->icon), a->name);
            it->setData(Qt::UserRole, a->id);
            list->addItem(it);
        }
        for (int i = 0; i < list->count(); ++i) {
            auto *it = list->item(i);
            const AppInfo *x = Apps::get().byId(it->data(Qt::UserRole).toString());
            if (x) it->setText(x->name + (x->id == a->id ? i18n("  ✓ predeterminada") : QString()));
        }
    });
    return w;
}

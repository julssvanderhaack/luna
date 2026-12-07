// Metadatos tab: audio/video facts read with FFmpeg (libavformat), image facts
// with Qt. The media files are made on the spot with the ffmpeg command.
#include "properties.h"
#include <QApplication>
#include <QFile>
#include <QImage>
#include <QProcess>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>

namespace {
using Details = QList<QPair<QString, QList<QPair<QString, QString>>>>;

QString get(const Details &d, const QString &section, const QString &label)
{
    for (const auto &s : d)
        if (s.first == section)
            for (const auto &kv : s.second)
                if (kv.first == label) return kv.second;
    return {};
}

bool hasSection(const Details &d, const QString &section)
{
    for (const auto &s : d)
        if (s.first == section) return true;
    return false;
}

QString dump(const Details &d)
{
    QString out;
    for (const auto &s : d) {
        out += "[" + s.first + "]\n";
        for (const auto &kv : s.second) out += "  " + kv.first + ": " + kv.second + "\n";
    }
    return out;
}
} // namespace

class TestMedia : public QObject {
    Q_OBJECT
    QTemporaryDir m_dir;

    // ffmpeg -y <args> <dir>/<name>; skips the test when ffmpeg or an encoder is missing
    bool make(const QString &name, QStringList args)
    {
        if (QStandardPaths::findExecutable("ffmpeg").isEmpty()) return false;
        QProcess p;
        p.setProcessChannelMode(QProcess::MergedChannels);
        args.prepend("-y");
        args.prepend("-hide_banner");
        args << m_dir.filePath(name);
        p.start("ffmpeg", args);
        if (!p.waitForFinished(60000) || p.exitCode() != 0) {
            qWarning().noquote() << p.readAll().right(600);
            return false;
        }
        return true;
    }

private slots:
    void mp3Tags()
    {
        if (!make("cancion.mp3", {"-f", "lavfi", "-i", "sine=frequency=440:duration=3", "-ac", "2", "-ar", "44100",
                                  "-c:a", "libmp3lame", "-b:a", "128k", "-metadata", "title=Maullido",
                                  "-metadata", "artist=Luna", "-metadata", "album=Gatos", "-metadata", "track=3/12",
                                  "-metadata", "date=2024", "-metadata", "genre=Pop"}))
            QSKIP("ffmpeg/libmp3lame not available");
        const Details d = mediaDetails(m_dir.filePath("cancion.mp3"), false);
        qInfo().noquote() << "\n" + dump(d);
        QCOMPARE(get(d, "General", "Título"), QString("Maullido"));
        QCOMPARE(get(d, "General", "Artista"), QString("Luna"));
        QCOMPARE(get(d, "General", "Álbum"), QString("Gatos"));
        QCOMPARE(get(d, "General", "Pista"), QString("3 de 12"));
        QCOMPARE(get(d, "General", "Año"), QString("2024"));
        QCOMPARE(get(d, "General", "Contenedor"), QString("MP3"));
        QCOMPARE(get(d, "General", "Duración"), QString("0:03"));
        QCOMPARE(get(d, "Audio", "Códec"), QString("MP3"));
        QCOMPARE(get(d, "Audio", "Canales"), QString("2 (estéreo)"));
        QCOMPARE(get(d, "Audio", "Frecuencia de muestreo"), QString("44.1 kHz"));
        QCOMPARE(get(d, "Audio", "Tasa de bits"), QString("128 kb/s"));
        QVERIFY(!hasSection(d, "Vídeo"));

        // the quick preview's short list
        const auto s = mediaSummary(m_dir.filePath("cancion.mp3"));
        QVERIFY(s.contains(qMakePair(QString("Artista"), QString("Luna"))));
        QVERIFY(s.contains(qMakePair(QString("Duración"), QString("0:03"))));
    }

    void coverIsNotVideo()
    {
        QImage cover(64, 64, QImage::Format_RGB32);
        cover.fill(Qt::blue);
        QVERIFY(cover.save(m_dir.filePath("cover.png")));
        if (!make("tapa.mp3", {"-f", "lavfi", "-i", "sine=duration=1", "-i", m_dir.filePath("cover.png"),
                               "-map", "0", "-map", "1", "-c:a", "libmp3lame", "-c:v", "png",
                               "-disposition:v", "attached_pic", "-metadata", "title=Con tapa"}))
            QSKIP("ffmpeg/libmp3lame not available");
        const Details d = mediaDetails(m_dir.filePath("tapa.mp3"), false);
        QCOMPARE(get(d, "General", "Título"), QString("Con tapa"));
        QVERIFY(hasSection(d, "Audio"));
        QVERIFY2(!hasSection(d, "Vídeo"), qPrintable(dump(d)));
    }

    void oggTagsLiveOnTheStream()
    {
        if (!make("voz.opus", {"-f", "lavfi", "-i", "sine=duration=2", "-ac", "1", "-c:a", "libopus",
                               "-metadata", "title=Ronroneo", "-metadata", "artist=Luna"}))
            QSKIP("ffmpeg/libopus not available");
        const Details d = mediaDetails(m_dir.filePath("voz.opus"), false);
        qInfo().noquote() << "\n" + dump(d);
        QCOMPARE(get(d, "General", "Título"), QString("Ronroneo"));
        QCOMPARE(get(d, "General", "Artista"), QString("Luna"));
        QCOMPARE(get(d, "General", "Contenedor"), QString("Ogg"));
        QCOMPARE(get(d, "Audio", "Códec"), QString("Opus"));
        QCOMPARE(get(d, "Audio", "Canales"), QString("1 (mono)"));
    }

    void flacDepth()
    {
        if (!make("hifi.flac", {"-f", "lavfi", "-i", "sine=duration=1", "-ar", "96000", "-sample_fmt", "s32", "-c:a", "flac"}))
            QSKIP("ffmpeg/flac not available");
        const Details d = mediaDetails(m_dir.filePath("hifi.flac"), false);
        qInfo().noquote() << "\n" + dump(d);
        QCOMPARE(get(d, "Audio", "Códec"), QString("FLAC"));
        QCOMPARE(get(d, "Audio", "Profundidad"), QString("24 bits"));
        QCOMPARE(get(d, "Audio", "Frecuencia de muestreo"), QString("96 kHz"));
        QVERIFY(!get(d, "Audio", "Tasa de bits").isEmpty());   // falls back to the file's rate
    }

    void matroskaVideo()
    {
        QFile srt(m_dir.filePath("subs.srt"));
        QVERIFY(srt.open(QIODevice::WriteOnly));
        srt.write("1\n00:00:00,000 --> 00:00:01,000\nMiau\n");
        srt.close();
        if (!make("peli.mkv", {"-f", "lavfi", "-i", "testsrc=size=1280x720:rate=25:duration=2", "-f", "lavfi", "-i", "sine=duration=2",
                               "-i", srt.fileName(), "-map", "0", "-map", "1", "-map", "1", "-map", "2",
                               "-c:v", "libx264", "-profile:v", "high", "-pix_fmt", "yuv420p", "-preset", "ultrafast",
                               "-c:a", "aac", "-c:s", "srt", "-metadata:s:a:0", "language=spa", "-metadata:s:a:1", "language=eng",
                               "-metadata:s:s:0", "language=fra", "-metadata", "title=Peli"}))
            QSKIP("ffmpeg/libx264 not available");
        const Details d = mediaDetails(m_dir.filePath("peli.mkv"), false);
        qInfo().noquote() << "\n" + dump(d);
        QCOMPARE(get(d, "General", "Título"), QString("Peli"));
        QCOMPARE(get(d, "General", "Contenedor"), QString("Matroska"));
        QVERIFY(get(d, "Vídeo", "Códec").startsWith("H.264 (AVC) · "));   // + the profile
        QCOMPARE(get(d, "Vídeo", "Resolución"), QString("1280 × 720"));
        QCOMPARE(get(d, "Vídeo", "Relación de aspecto"), QString("16:9"));
        QCOMPARE(get(d, "Vídeo", "Fotogramas por segundo"), QString("25"));
        QCOMPARE(get(d, "Vídeo", "Profundidad de color"), QString("8 bits"));
        QCOMPARE(get(d, "Audio 1", "Idioma"), QString("español"));
        QCOMPARE(get(d, "Audio 2", "Idioma"), QString("English"));
        QVERIFY(get(d, "Audio 1", "Códec").startsWith("AAC"));
        QCOMPARE(get(d, "Subtítulos", "Pistas"), QString("français"));
        QVERIFY(get(d, "General", "Año").isEmpty());   // videos show no year
    }

    void image()
    {
        QImage img(320, 200, QImage::Format_RGB32);
        img.fill(Qt::red);
        QVERIFY(img.save(m_dir.filePath("foto.png")));
        const Details d = mediaDetails(m_dir.filePath("foto.png"), true);
        QCOMPARE(get(d, "Imagen", "Formato"), QString("PNG"));
        QCOMPARE(get(d, "Imagen", "Dimensiones"), QString("320 × 200 píxeles"));
    }

    void notMedia()
    {
        QFile f(m_dir.filePath("nada.mp4"));
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write("esto no es un vídeo");
        f.close();
        QVERIFY(mediaDetails(f.fileName(), false).isEmpty());
        QVERIFY(mediaDetails(m_dir.filePath("no-existe.mp3"), false).isEmpty());
        QVERIFY(mediaDetails(f.fileName(), true).isEmpty());
    }
};

QTEST_MAIN(TestMedia)
#include "tst_media.moc"

#include "actions.h"
#include "i18n.h"
#include "settings.h"
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QProcess>
#include <QRegularExpression>
#include <QStandardPaths>

QString Actions::folder()
{
    const QString dir = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + "/luna/acciones";
    if (!QFileInfo::exists(dir) && QDir().mkpath(dir)) {
        // an example to start from: not executable, so it stays out of the menu
        QFile f(dir + "/ejemplo.sh");
        if (f.open(QIODevice::WriteOnly)) {
            f.write(i18n("#!/bin/sh\n"
                         "# Nombre: Convertir a MP3\n"
                         "# Tipos: audio/*; video/*\n"
                         "# Terminal: sí\n"
                         "#\n"
                         "# Las acciones de Luna son programas de esta carpeta. Reciben los archivos\n"
                         "# seleccionados como argumentos y se ejecutan en la carpeta que los contiene.\n"
                         "# Haz este archivo ejecutable (chmod +x) para que salga en el menú.\n"
                         "for f in \"$@\"; do\n"
                         "  ffmpeg -n -i \"$f\" -q:a 2 \"${f%.*}.mp3\"\n"
                         "done\n").toUtf8());
        }
    }
    return dir;
}

Actions::Action Actions::parse(const QString &path, const QByteArray &head)
{
    Action a;
    a.path = path;
    a.name = QFileInfo(path).completeBaseName();
    static const QRegularExpression line(R"(^#\s*(\w+)\s*:\s*(.*?)\s*$)");
    int n = 0;
    for (const QByteArray &raw : head.split('\n')) {
        if (++n > 30) break;
        const QRegularExpressionMatch m = line.match(QString::fromUtf8(raw));
        if (!m.hasMatch()) continue;
        const QString key = m.captured(1).toLower(), value = m.captured(2);
        if (key == "nombre" || key == "name") a.name = value;
        else if (key == "tipos" || key == "types")
            for (const QString &t : value.split(QRegularExpression("[;,\\s]+"), Qt::SkipEmptyParts)) a.types << t.toLower();
        else if (key == "terminal") a.terminal = QStringList{"sí", "si", "yes", "true", "1"}.contains(value.toLower());
    }
    return a;
}

QList<Actions::Action> Actions::all()
{
    QList<Action> out;
    for (const QFileInfo &fi : QDir(folder()).entryInfoList(QDir::Files | QDir::Executable, QDir::Name)) {
        QFile f(fi.absoluteFilePath());
        if (!f.open(QIODevice::ReadOnly)) continue;
        out << parse(fi.absoluteFilePath(), f.read(4096));
    }
    std::sort(out.begin(), out.end(), [](const Action &x, const Action &y) { return QString::localeAwareCompare(x.name, y.name) < 0; });
    return out;
}

bool Actions::matches(const Action &a, const QStringList &mimes)
{
    for (const QString &m : mimes) {
        const bool dir = m == "inode/directory";
        bool ok = false;
        if (a.types.isEmpty()) ok = !dir;   // by default: files
        for (const QString &t : a.types) {
            if (t == "carpeta" || t == "carpetas" || t == "folder" || t == "inode/directory") ok |= dir;
            else if (t == "*") ok = true;
            else if (!dir) ok |= QRegularExpression(QRegularExpression::wildcardToRegularExpression(t)).match(m).hasMatch();
        }
        if (!ok) return false;
    }
    return !mimes.isEmpty();
}

void Actions::run(const Action &a, const QStringList &paths, const QString &cwd, const std::function<void(const QString &)> &report)
{
    if (a.terminal) {
        QStringList cmd = QProcess::splitCommand(Settings::get().terminal);
        if (cmd.isEmpty()) cmd = {"xdg-terminal-exec"};
        const QString prog = cmd.takeFirst();
        cmd << a.path << paths;
        if (!QProcess::startDetached(prog, cmd, cwd)) report(i18n("No se pudo abrir el terminal para «%1»").arg(a.name));
        return;
    }
    auto *p = new QProcess(qApp);
    p->setWorkingDirectory(cwd);
    p->setProcessChannelMode(QProcess::SeparateChannels);
    QObject::connect(p, &QProcess::finished, p, [p, name = a.name, report](int code, QProcess::ExitStatus st) {
        p->deleteLater();
        if (st == QProcess::NormalExit && code == 0) return;
        const QStringList err = QString::fromUtf8(p->readAllStandardError()).trimmed().split('\n');
        report(i18n("«%1» falló: %2").arg(name, err.last().isEmpty() ? i18n("código %1").arg(code) : err.last()));
    });
    QObject::connect(p, &QProcess::errorOccurred, p, [p, name = a.name, report](QProcess::ProcessError e) {
        if (e != QProcess::FailedToStart) return;
        p->deleteLater();
        report(i18n("No se pudo ejecutar «%1»").arg(name));
    });
    p->start(a.path, paths);
}

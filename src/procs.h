// Child processes of a widget that is going away.
#pragma once
#include <QObject>
#include <QProcess>

// A QProcess still running when it is destroyed waits for its child and
// then emits finished(), whose slots would reach an owner already half torn
// down (closing a window during git status or lsblk crashed). Call this
// from the owner's destructor, while it is still whole: the processes are
// cut loose and stopped first.
inline void stopChildProcesses(QObject *owner)
{
    for (QProcess *p : owner->findChildren<QProcess *>(Qt::FindDirectChildrenOnly)) {
        p->disconnect();
        if (p->state() != QProcess::NotRunning) {
            p->kill();
            p->waitForFinished(1000);
        }
    }
}

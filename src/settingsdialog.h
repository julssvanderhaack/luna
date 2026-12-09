// Preferences window: every change applies live and is saved immediately.
// Laid out like SkyTermX's and Cid's: page buttons on top, a footer below.
#pragma once
#include <QDialog>

class QButtonGroup;
class QFormLayout;
class QHBoxLayout;
class QStackedWidget;

class SettingsDialog : public QDialog {
    Q_OBJECT
public:
    explicit SettingsDialog(QWidget *parent = nullptr);
    void showPage(const QString &title);

private:
    QFormLayout *page(const QString &title);
    void restartLuna();
    QButtonGroup *m_nav;
    QHBoxLayout *m_navRow;
    QStackedWidget *m_pages;
};

// SPDX-License-Identifier: GPL-3.0-or-later

#include "Lab.h"

#include <QCommandLineParser>
#include <QGuiApplication>
#include <QLocale>
#include <QQmlApplicationEngine>
#include <QTranslator>

#ifdef Q_OS_UNIX
#include <QSocketNotifier>
#include <unistd.h>
#endif

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("Alignment Lab"));

    Lab lab;
    QCommandLineParser options;
    options.addHelpOption();
    const QCommandLineOption job(QStringLiteral("swiftify-job"), QStringLiteral("Open a Swiftify handoff."), QStringLiteral("file"));
    options.addOption(job);
    options.process(app);
    if (options.isSet(job) && !lab.loadSwiftifyJob(options.value(job))) {
        return 1;
    }
#ifdef Q_OS_UNIX
    QSocketNotifier parentPipe(STDIN_FILENO, QSocketNotifier::Read);
    parentPipe.setEnabled(lab.linked());
    QObject::connect(&parentPipe, &QSocketNotifier::activated, &app, [&] {
        char unused;
        if (::read(STDIN_FILENO, &unused, 1) == 0) {
            parentPipe.setEnabled(false);
            app.quit();
        }
    });
#endif
    QTranslator translator;
    const QString language = lab.uiLanguage();
    const QLocale locale = (language.isEmpty() || language == QLatin1StringView("system"))
        ? QLocale::system() : QLocale(language);
    if (locale.language() == QLocale::Japanese && translator.load(QStringLiteral(":/i18n/alignment-lab_ja.qm"))) {
        app.installTranslator(&translator);
    }
    QQmlApplicationEngine engine;
    engine.setInitialProperties({{QStringLiteral("lab"), QVariant::fromValue(&lab)}});
    engine.loadFromModule(QStringLiteral("Swiftify.AlignmentLab"), QStringLiteral("Main"));
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }
    lab.refresh();
    return app.exec();
}

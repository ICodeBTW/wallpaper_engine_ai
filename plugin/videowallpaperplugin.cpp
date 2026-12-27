#include <clocale>

#include <QDebug>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QOpenGLContext>
#include <QOpenGLFramebufferObject>
#include <QQmlEngine>
#include <QQmlExtensionPlugin>
#include <QQuickFramebufferObject>
#include <QTimer>
#include <QtGlobal>
#include <QtGui/qpa/qplatformnativeinterface.h>

extern "C" {
void *we_engine_create_from_config_gl(const char *config_path,
                                      void *(*get_proc_address)(void *, const char *),
                                      void *get_proc_address_ctx,
                                      void *wl_display);
int we_engine_render_gl(void *engine, int fbo, int internal_format, int width, int height);
void we_engine_destroy(void *engine);
}

namespace {

class VideoSurface : public QQuickFramebufferObject
{
    Q_OBJECT

public:
    explicit VideoSurface(QQuickItem *parent = nullptr)
        : QQuickFramebufferObject(parent)
    {
        // Qt sets LC_NUMERIC from the user's locale; libmpv requires "C".
        std::setlocale(LC_NUMERIC, "C");
        setAcceptedMouseButtons(Qt::NoButton);
        setAcceptHoverEvents(false);
        setFocusPolicy(Qt::NoFocus);
        m_timer.setInterval(16);
        connect(&m_timer, &QTimer::timeout, this, &QQuickItem::update);
        m_timer.start();
    }

protected:
    Renderer *createRenderer() const override;

private:
    QTimer m_timer;
};

class VideoRenderer : public QQuickFramebufferObject::Renderer
{
public:
    QOpenGLFramebufferObject *createFramebufferObject(const QSize &size) override
    {
        QOpenGLFramebufferObjectFormat format;
        format.setAttachment(QOpenGLFramebufferObject::NoAttachment);
        QOpenGLContext *gl = QOpenGLContext::currentContext();
        const bool gles2 = gl && gl->isOpenGLES() && gl->format().version().first < 3;
        format.setInternalTextureFormat(gles2 ? GL_RGBA : GL_RGBA8);
        return new QOpenGLFramebufferObject(size, format);
    }

    void render() override
    {
        QOpenGLFramebufferObject *fbo = framebufferObject();
        if (!fbo || !fbo->isValid()) {
            return;
        }

        if (m_failed && m_retryTimer.hasExpired(1000)) {
            m_failed = false;
        }

        if (!m_engine && !m_failed) {
            void *wlDisplay = nullptr;
            if (QGuiApplication::platformName() == QLatin1String("wayland")) {
                QPlatformNativeInterface *native = QGuiApplication::platformNativeInterface();
                if (native) {
                    wlDisplay = native->nativeResourceForIntegration("wl_display");
                }
            }
            m_engine = we_engine_create_from_config_gl(nullptr, &getProcAddress, nullptr, wlDisplay);
            if (m_engine) {
                qInfo() << "VideoSurface: playing Wallpaper Playlist from ~/.config/wallpaper_engine/config";
            } else {
                qWarning() << "VideoSurface: no playable Wallpaper Clip; leaving surface transparent";
                m_failed = true;
                m_retryTimer.start();
            }
        }

        if (m_engine) {
            fbo->bind();
            const int rc = we_engine_render_gl(m_engine,
                                               static_cast<int>(fbo->handle()),
                                               static_cast<int>(fbo->format().internalTextureFormat()),
                                               fbo->width(),
                                               fbo->height());
            fbo->release();
            if (rc == -1) {
                qWarning() << "VideoSurface: render failed; retrying";
                we_engine_destroy(m_engine);
                m_engine = nullptr;
                m_failed = true;
                m_retryTimer.start();
            }
        }

        if (!m_engine) {
            // Keep the surface transparent so Plasma's static wallpaper shows through.
            glClearColor(0.0f, 0.0f, 0.0f, 0.0f);
            glClear(GL_COLOR_BUFFER_BIT);
        }
    }

    ~VideoRenderer() override
    {
        if (m_engine) {
            we_engine_destroy(m_engine);
        }
    }

private:
    static void *getProcAddress(void *, const char *name)
    {
        QOpenGLContext *gl = QOpenGLContext::currentContext();
        return gl ? reinterpret_cast<void *>(gl->getProcAddress(name)) : nullptr;
    }

    void *m_engine = nullptr;
    bool m_failed = false;
    QElapsedTimer m_retryTimer;
};

QQuickFramebufferObject::Renderer *VideoSurface::createRenderer() const
{
    return new VideoRenderer();
}

class VideowallpaperPlugin : public QQmlExtensionPlugin
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QQmlExtensionInterface_iid)

public:
    void registerTypes(const char *uri) override
    {
        Q_ASSERT(QLatin1String(uri) == QLatin1String("org.badcannon.videowallpaper"));
        qmlRegisterType<VideoSurface>(uri, 1, 0, "VideoSurface");
    }
};

} // namespace

#include "videowallpaperplugin.moc"

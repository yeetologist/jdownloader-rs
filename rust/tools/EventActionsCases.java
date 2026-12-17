import java.lang.reflect.Method;
import java.util.*;
import org.appwork.storage.config.annotations.DefaultBooleanValue;
import org.appwork.storage.config.annotations.DefaultEnumValue;
import org.appwork.storage.config.annotations.DefaultIntValue;
import org.appwork.storage.config.annotations.SpinnerValidator;
import org.jdownloader.extensions.eventscripter.EventTrigger;
import org.jdownloader.extensions.eventscripter.ScriptEntry;
import org.jdownloader.extensions.shutdown.Mode;
import org.jdownloader.extensions.shutdown.ShutdownConfig;

public class EventActionsCases {
    private static String esc(String value) {
        return value.replace("\\", "\\\\").replace("\"", "\\\"");
    }

    public static void main(String[] args) throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");

        ScriptEntry defaultEntry = new ScriptEntry();
        System.out.println("RESULT {\"case\":\"script_entry_defaults\",\"enabled\":"
            + defaultEntry.isEnabled()
            + ",\"trigger\":\"" + defaultEntry.getEventTrigger().name()
            + "\",\"settings_empty\":" + defaultEntry.getEventTriggerSettings().isEmpty() + "}");

        EventTrigger[] relevant = new EventTrigger[] {
            EventTrigger.ON_DOWNLOAD_CONTROLLER_START,
            EventTrigger.ON_DOWNLOAD_CONTROLLER_STOPPED,
            EventTrigger.ON_PACKAGE_FINISHED,
            EventTrigger.ON_ARCHIVE_EXTRACTED,
            EventTrigger.ON_NEW_FILE,
            EventTrigger.ON_DOWNLOADS_PAUSE,
            EventTrigger.ON_DOWNLOADS_RUNNING,
            EventTrigger.ON_DOWNLOADS_STOPPED,
            EventTrigger.NONE
        };
        for (EventTrigger trigger : relevant) {
            System.out.println("RESULT {\"case\":\"event_trigger\",\"name\":\""
                + esc(trigger.name())
                + "\",\"sync_supported\":" + trigger.isSynchronousSupported()
                + ",\"default_sync\":" + trigger.isDefaultSynchronous() + "}");
        }

        StringBuilder modes = new StringBuilder();
        for (int i = 0; i < Mode.values().length; i++) {
            if (i > 0) modes.append(",");
            modes.append("\"").append(Mode.values()[i].name()).append("\"");
        }
        System.out.println("RESULT {\"case\":\"shutdown_modes\",\"modes\":[" + modes + "]}");

        Method active = ShutdownConfig.class.getMethod("isShutdownActive");
        Method activeByDefault = ShutdownConfig.class.getMethod("isShutdownActiveByDefaultEnabled");
        Method showWarning = ShutdownConfig.class.getMethod("isShowWarningDialog");
        Method forceShutdown = ShutdownConfig.class.getMethod("isForceShutdownEnabled");
        Method countdown = ShutdownConfig.class.getMethod("getCountdownTime");
        Method mode = ShutdownConfig.class.getMethod("getShutdownMode");
        SpinnerValidator spinner = countdown.getAnnotation(SpinnerValidator.class);

        System.out.println("RESULT {\"case\":\"shutdown_config_defaults\""
            + ",\"shutdown_active\":" + active.getAnnotation(DefaultBooleanValue.class).value()
            + ",\"shutdown_active_by_default\":" + activeByDefault.getAnnotation(DefaultBooleanValue.class).value()
            + ",\"show_warning_dialog\":" + showWarning.getAnnotation(DefaultBooleanValue.class).value()
            + ",\"force_shutdown\":" + forceShutdown.getAnnotation(DefaultBooleanValue.class).value()
            + ",\"default_mode\":\"" + mode.getAnnotation(DefaultEnumValue.class).value() + "\""
            + ",\"countdown_default\":" + countdown.getAnnotation(DefaultIntValue.class).value()
            + ",\"countdown_min\":" + spinner.min()
            + ",\"countdown_max\":" + spinner.max()
            + ",\"countdown_step\":" + spinner.step() + "}");
    }
}

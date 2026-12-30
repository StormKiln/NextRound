#import <UIKit/UIKit.h>
#import <UserNotifications/UserNotifications.h>
#include <os/log.h>
#include <time.h>

static os_log_t alerts_log(void) { return os_log_create("com.stormkiln.nextround", "alerts"); }

// Unlike CLOCK_UPTIME_RAW, this keeps counting while the device sleeps.
unsigned long long nr_clock_nanoseconds(void) { return clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW); }

// Reports on the main thread for the rest of the process, so the observers are never removed.
void nr_watch_visibility(void (*changed)(void *context, int visible), void *context) {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserverForName:UIApplicationDidEnterBackgroundNotification
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification *note) { changed(context, 0); }];
    [center addObserverForName:UIApplicationWillEnterForegroundNotification
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification *note) { changed(context, 1); }];
}

void nr_alerts_clear(void) {
    UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
    [center removeAllPendingNotificationRequests];
    [center removeAllDeliveredNotifications];
}

// Takes a JSON array of { after: milliseconds, title, body }. Must be called on the main thread.
void nr_alerts_schedule(const char *json) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:json length:strlen(json)];
        NSArray<NSDictionary *> *alerts = [NSJSONSerialization JSONObjectWithData:data
                                                                          options:0
                                                                            error:nil];
        if (alerts.count == 0) return;
        // Requests are handed over asynchronously; hold off suspension until all have arrived.
        UIApplication *app = UIApplication.sharedApplication;
        __block UIBackgroundTaskIdentifier task = UIBackgroundTaskInvalid;
        void (^finish)(void) = ^{
            if (task == UIBackgroundTaskInvalid) return;
            [app endBackgroundTask:task];
            task = UIBackgroundTaskInvalid;
        };
        task = [app beginBackgroundTaskWithExpirationHandler:finish];
        dispatch_group_t group = dispatch_group_create();
        UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
        [alerts enumerateObjectsUsingBlock:^(NSDictionary *alert, NSUInteger index, BOOL *stop) {
            UNMutableNotificationContent *content = [UNMutableNotificationContent new];
            content.title = alert[@"title"];
            content.body = alert[@"body"];
            content.sound = UNNotificationSound.defaultSound;
            content.threadIdentifier = @"workout";
            UNTimeIntervalNotificationTrigger *trigger = [UNTimeIntervalNotificationTrigger
                triggerWithTimeInterval:MAX([alert[@"after"] doubleValue] / 1000, 0.1)
                                repeats:NO];
            NSString *identifier = [NSString stringWithFormat:@"cue-%lu", (unsigned long)index];
            dispatch_group_enter(group);
            [center addNotificationRequest:[UNNotificationRequest requestWithIdentifier:identifier
                                                                                content:content
                                                                                trigger:trigger]
                     withCompletionHandler:^(NSError *error) { dispatch_group_leave(group); }];
        }];
        dispatch_group_notify(group, dispatch_get_main_queue(), finish);
    }
}

// Calls `done` exactly once, on an arbitrary queue. Asking again after an answer shows no prompt.
void nr_alerts_permission(int ask, void (*done)(void *context, int allowed), void *context) {
    UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
    os_log(alerts_log(), "Permission: %{public}s", ask ? "asking" : "checking");
    if (ask) {
        [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
                              completionHandler:^(BOOL granted, NSError *error) {
                                  os_log(alerts_log(), "Permission: granted=%d error=%{public}@", granted, error);
                                  done(context, granted ? 1 : 0);
                              }];
        return;
    }
    [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
        os_log(alerts_log(), "Permission: status=%ld", (long)settings.authorizationStatus);
        done(context, settings.authorizationStatus == UNAuthorizationStatusAuthorized ? 1 : 0);
    }];
}

void nr_alerts_open_settings(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        NSURL *url = [NSURL URLWithString:UIApplicationOpenNotificationSettingsURLString];
        [UIApplication.sharedApplication openURL:url options:@{} completionHandler:nil];
    });
}

#import <UIKit/UIKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

// status: 1 done, 0 cancelled, -1 failed with an optional message. Called exactly once, on the main thread.
typedef void (*NRDocumentDone)(void *context, int status, const unsigned char *bytes, size_t length,
                               const char *message);

@interface NRDocumentPicker : NSObject <UIDocumentPickerDelegate>
@property(nonatomic) NRDocumentDone done;
@property(nonatomic) void *context;
@property(nonatomic) size_t limit;
@property(nonatomic) BOOL saving;
@property(nonatomic) NSURL *temporary;
@end

// UIDocumentPickerViewController holds its delegate weakly. Rust allows one picker at a time.
static NRDocumentPicker *nr_active;

@implementation NRDocumentPicker
- (void)finish:(int)status data:(NSData *)data error:(NSError *)error {
    if (!self.done) return;
    NRDocumentDone done = self.done;
    self.done = NULL;
    if (self.temporary) [NSFileManager.defaultManager removeItemAtURL:self.temporary error:nil];
    done(self.context, status, data.bytes, data.length, error.localizedDescription.UTF8String);
    nr_active = nil;
}
- (void)documentPickerWasCancelled:(UIDocumentPickerViewController *)controller {
    [self finish:0 data:nil error:nil];
}
- (void)documentPicker:(UIDocumentPickerViewController *)controller
    didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    if (self.saving) {
        [self finish:1 data:nil error:nil];
        return;
    }
    NSURL *url = urls.firstObject;
    BOOL scoped = [url startAccessingSecurityScopedResource];
    NSError *error = nil;
    NSNumber *regular = nil;
    NSData *data = nil;
    [url getResourceValue:&regular forKey:NSURLIsRegularFileKey error:&error];
    if (regular.boolValue && !error) {
        NSFileHandle *file = [NSFileHandle fileHandleForReadingFromURL:url error:&error];
        data = [file readDataUpToLength:self.limit + 1 error:&error];
        [file closeAndReturnError:nil];
    }
    if (scoped) [url stopAccessingSecurityScopedResource];
    BOOL valid = data.length > 0 && data.length <= self.limit && !error;
    [self finish:valid ? 1 : -1 data:valid ? data : nil error:error];
}
@end

static UIViewController *nr_presenter(void) {
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            UIViewController *controller = window.rootViewController;
            if (!controller || window.hidden) continue;
            while (controller.presentedViewController) controller = controller.presentedViewController;
            return controller;
        }
    }
    return nil;
}

// Must be called on the main thread. The picker returns immediately and reports through `done`.
void nr_document(int saving, int csv, const char *name, const unsigned char *bytes, size_t length,
                 size_t limit, NRDocumentDone done, void *context) {
    @autoreleasepool {
        NRDocumentPicker *delegate = [NRDocumentPicker new];
        delegate.done = done;
        delegate.context = context;
        delegate.limit = limit;
        delegate.saving = saving != 0;
        nr_active = delegate;
        UIViewController *presenter = nr_presenter();
        if (!presenter) {
            [delegate finish:-1 data:nil error:nil];
            return;
        }
        UIDocumentPickerViewController *picker;
        if (saving) {
            // Exporting copies a file, so write one with the suggested name to a private directory first.
            NSURL *directory = [[NSURL fileURLWithPath:NSTemporaryDirectory()]
                URLByAppendingPathComponent:NSUUID.UUID.UUIDString isDirectory:YES];
            NSURL *file = [directory URLByAppendingPathComponent:@(name)];
            NSError *error = nil;
            delegate.temporary = directory;
            if (![NSFileManager.defaultManager createDirectoryAtURL:directory
                                        withIntermediateDirectories:YES attributes:nil error:&error] ||
                ![[NSData dataWithBytes:bytes length:length] writeToURL:file
                    options:NSDataWritingAtomic error:&error]) {
                [delegate finish:-1 data:nil error:error];
                return;
            }
            picker = [[UIDocumentPickerViewController alloc] initForExportingURLs:@[ file ] asCopy:YES];
        } else {
            picker = [[UIDocumentPickerViewController alloc]
                initForOpeningContentTypes:@[ csv ? UTTypeCommaSeparatedText : UTTypeJSON ]];
        }
        picker.delegate = delegate;
        [presenter presentViewController:picker animated:YES completion:nil];
    }
}

#import <CloudKit/CloudKit.h>
#include <TargetConditionals.h>
#include <os/log.h>
#if TARGET_OS_IOS
#import <UIKit/UIKit.h>
#endif

// Moves opaque records between this app and the person's private iCloud database. Every decision
// about their content is made in Rust; see src/sync.rs and src/cloud.rs.

typedef void (*nr_sync_event)(void *context, unsigned long long generation, const char *json);

static NSString *const kZone = @"NextRound";
static NSString *const kType = @"Item";

static os_log_t sync_log(void) { return os_log_create("com.stormkiln.nextround", "sync"); }

// Only packaged builds that are signed for iCloud carry this key. CloudKit stops the app when the
// entitlement is missing, so nothing below may run without it.
static NSString *container_identifier(void) {
    id value = [NSBundle.mainBundle objectForInfoDictionaryKey:@"NextRoundCloudContainer"];
    return [value isKindOfClass:NSString.class] && [value length] > 0 ? value : nil;
}
static CKContainer *container(void) {
    return [CKContainer containerWithIdentifier:container_identifier()];
}
static CKRecordZoneID *zone_id(void) {
    return [[CKRecordZoneID alloc] initWithZoneName:kZone ownerName:CKCurrentUserDefaultName];
}

static NSString *encode(id<NSSecureCoding> object) {
    NSData *data = [NSKeyedArchiver archivedDataWithRootObject:object
                                         requiringSecureCoding:YES
                                                         error:nil];
    return [data base64EncodedStringWithOptions:0] ?: @"";
}
// A record without its content: identity and version only.
static NSString *encode_tag(CKRecord *record) {
    NSKeyedArchiver *archiver = [[NSKeyedArchiver alloc] initRequiringSecureCoding:YES];
    [record encodeSystemFieldsWithCoder:archiver];
    [archiver finishEncoding];
    return [archiver.encodedData base64EncodedStringWithOptions:0];
}
static CKRecord *decode_tag(NSString *tag) {
    NSData *data = [[NSData alloc] initWithBase64EncodedString:tag options:0];
    if (!data) return nil;
    NSKeyedUnarchiver *archive = [[NSKeyedUnarchiver alloc] initForReadingFromData:data error:nil];
    archive.requiresSecureCoding = YES;
    CKRecord *record = [[CKRecord alloc] initWithCoder:archive];
    [archive finishDecoding];
    return record;
}

@interface NRSync : NSObject <CKSyncEngineDelegate>
@property(nonatomic) unsigned long long generation;
@property(nonatomic) nr_sync_event event;
@property(nonatomic) void *context;
// Cleared by `stop` on another thread.
@property(atomic, strong) CKSyncEngine *engine;
// Whether iCloud ever confirmed the zone. If it is gone after that, someone deleted it.
@property(atomic) BOOL zoneKnown;
// Record name to { version, payload, tag }. Guarded by @synchronized(self).
@property(nonatomic, copy) NSDictionary<NSString *, NSDictionary *> *queue;
@property(nonatomic, strong) id observer;
@end

@implementation NRSync

- (void)report:(NSDictionary *)event {
    NSData *json = [NSJSONSerialization dataWithJSONObject:event options:0 error:nil];
    if (!json) return;
    NSString *text = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
    self.event(self.context, self.generation, text.UTF8String);
}

- (void)startWithState:(NSString *)state zone:(BOOL)zone {
    CKSyncEngineStateSerialization *serialization = nil;
    if (state) {
        NSData *data = [[NSData alloc] initWithBase64EncodedString:state options:0];
        serialization = data ? [NSKeyedUnarchiver
                                   unarchivedObjectOfClass:CKSyncEngineStateSerialization.class
                                                  fromData:data
                                                     error:nil]
                             : nil;
    }
    CKSyncEngineConfiguration *configuration =
        [[CKSyncEngineConfiguration alloc] initWithDatabase:container().privateCloudDatabase
                                         stateSerialization:serialization
                                                   delegate:self];
    self.engine = [[CKSyncEngine alloc] initWithConfiguration:configuration];
    self.zoneKnown = zone;
    if (!zone) [self createZone];
    [self checkAccount];
    __weak NRSync *weak = self;
    self.observer = [NSNotificationCenter.defaultCenter
        addObserverForName:CKAccountChangedNotification
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification *note) { [weak checkAccount]; }];
}

- (void)stop {
    if (self.observer) [NSNotificationCenter.defaultCenter removeObserver:self.observer];
    self.observer = nil;
    CKSyncEngine *engine = self.engine;
    self.engine = nil;
    [engine cancelOperationsWithCompletionHandler:^{
    }];
}

- (void)checkAccount {
    [container() accountStatusWithCompletionHandler:^(CKAccountStatus status, NSError *error) {
        [self report:@{ @"event" : @"account", @"value" : @(status) }];
    }];
}

- (void)createZone {
    CKRecordZone *zone = [[CKRecordZone alloc] initWithZoneID:zone_id()];
    [self.engine.state addPendingDatabaseChanges:@[ [[CKSyncEnginePendingZoneSave alloc]
                                                     initWithZone:zone] ]];
}

- (void)replaceQueue:(NSDictionary<NSString *, NSDictionary *> *)queue {
    @synchronized(self) {
        self.queue = queue;
    }
    [self requeue];
}

// The engine drops a change that iCloud refused, so everything unsent is added again. It ignores
// changes that are already waiting.
- (void)requeue {
    NSDictionary *queue;
    @synchronized(self) {
        queue = self.queue;
    }
    NSMutableArray<CKSyncEnginePendingRecordZoneChange *> *changes = [NSMutableArray array];
    for (NSString *name in queue) {
        CKRecordID *recordID = [[CKRecordID alloc] initWithRecordName:name zoneID:zone_id()];
        [changes addObject:[[CKSyncEnginePendingRecordZoneChange alloc]
                               initWithRecordID:recordID
                                           type:CKSyncEnginePendingRecordZoneChangeTypeSaveRecord]];
    }
    if (changes.count > 0) [self.engine.state addPendingRecordZoneChanges:changes];
}

- (CKRecord *)recordForID:(CKRecordID *)recordID {
    NSDictionary *item;
    @synchronized(self) {
        item = self.queue[recordID.recordName];
    }
    if (!item) return nil;
    NSString *tag = item[@"tag"];
    CKRecord *record = [tag isKindOfClass:NSString.class] ? decode_tag(tag) : nil;
    if (![record.recordID isEqual:recordID]) {
        record = [[CKRecord alloc] initWithRecordType:kType recordID:recordID];
    }
    record[@"format"] = item[@"version"];
    // Encrypted before it leaves the device; Apple cannot read it with Advanced Data Protection.
    record.encryptedValues[@"payload"] = item[@"payload"];
    return record;
}

- (NSDictionary *)describe:(CKRecord *)record {
    id version = record[@"format"];
    id payload = record.encryptedValues[@"payload"];
    return @{
        @"name" : record.recordID.recordName,
        // A record without a readable version is kept as one from a newer app.
        @"version" : [version isKindOfClass:NSNumber.class] ? version : @(UINT32_MAX),
        @"payload" : [payload isKindOfClass:NSString.class] ? payload : @"",
        @"tag" : encode_tag(record),
    };
}

- (void)forget:(CKRecordID *)recordID {
    @synchronized(self) {
        NSMutableDictionary *queue = [self.queue mutableCopy];
        [queue removeObjectForKey:recordID.recordName];
        self.queue = queue;
    }
}

- (void)saved:(CKRecord *)record {
    NSString *name = record.recordID.recordName;
    @synchronized(self) {
        // Newer content may have been queued meanwhile.
        if (![self.queue[name][@"payload"] isEqual:record.encryptedValues[@"payload"]]) return;
        NSMutableDictionary *queue = [self.queue mutableCopy];
        [queue removeObjectForKey:name];
        self.queue = queue;
    }
}

- (void)failedToSave:(CKRecord *)record error:(NSError *)error {
    CKRecordID *recordID = record.recordID;
    NSInteger code = [error.domain isEqualToString:CKErrorDomain] ? error.code : 0;
    switch (code) {
        case CKErrorServerRecordChanged: {
            CKRecord *server = error.userInfo[CKRecordChangedErrorServerRecordKey];
            if (!server) break;
            [self forget:recordID];
            [self report:@{ @"event" : @"conflict", @"record" : [self describe:server] }];
            return;
        }
        case CKErrorUnknownItem:
            [self forget:recordID];
            [self report:@{ @"event" : @"vanished", @"name" : recordID.recordName }];
            return;
        case CKErrorZoneNotFound:
            // The records are queued again once the zone is saved.
            if (self.zoneKnown) {
                [self report:@{ @"event" : @"zoneDeleted" }];
            } else {
                [self createZone];
            }
            return;
        case CKErrorUserDeletedZone:
            [self report:@{ @"event" : @"zoneDeleted" }];
            return;
        case CKErrorBatchRequestFailed:
            // Another record in the batch failed; this one is sent again.
            [self.engine.state addPendingRecordZoneChanges:@[
                [[CKSyncEnginePendingRecordZoneChange alloc]
                    initWithRecordID:recordID
                                type:CKSyncEnginePendingRecordZoneChangeTypeSaveRecord]
            ]];
            return;
        default:
            break;
    }
    os_log_error(sync_log(), "Save failed: %{public}@ %ld", error.domain, (long)error.code);
    [self report:@{ @"event" : @"rejected", @"name" : recordID.recordName, @"code" : @(code) }];
}

- (void)syncEngine:(CKSyncEngine *)engine handleEvent:(CKSyncEngineEvent *)event {
    switch (event.type) {
        case CKSyncEngineEventTypeStateUpdate:
            [self report:@{
                @"event" : @"state",
                @"data" : encode(event.stateUpdateEvent.stateSerialization)
            }];
            break;
        case CKSyncEngineEventTypeAccountChange: {
            CKSyncEngineAccountChangeEvent *change = event.accountChangeEvent;
            if (change.changeType == CKSyncEngineAccountChangeTypeSignIn) {
                // The engine forgets pending work when the account changes. A zone that existed is
                // not created again: another device may have deleted it.
                if (!self.zoneKnown) [self createZone];
                [self report:@{
                    @"event" : @"signedIn",
                    @"user" : change.currentUser.recordName ?: @""
                }];
            } else if (change.changeType == CKSyncEngineAccountChangeTypeSignOut) {
                [self report:@{ @"event" : @"signedOut" }];
            } else {
                [self report:@{ @"event" : @"switched" }];
            }
            break;
        }
        case CKSyncEngineEventTypeFetchedDatabaseChanges:
            for (CKSyncEngineFetchedZoneDeletion *deletion in event.fetchedDatabaseChangesEvent
                     .deletions) {
                if (![deletion.zoneID.zoneName isEqualToString:kZone]) continue;
                BOOL reset = deletion.reason == CKSyncEngineZoneDeletionReasonEncryptedDataReset;
                if (reset) {
                    self.zoneKnown = NO;
                    [self createZone];
                }
                [self report:@{ @"event" : reset ? @"zoneLost" : @"zoneDeleted" }];
            }
            break;
        case CKSyncEngineEventTypeFetchedRecordZoneChanges: {
            CKSyncEngineFetchedRecordZoneChangesEvent *changes = event.fetchedRecordZoneChangesEvent;
            NSMutableArray *records = [NSMutableArray array];
            NSMutableArray *deleted = [NSMutableArray array];
            for (CKRecord *record in changes.modifications) [records addObject:[self describe:record]];
            for (CKSyncEngineFetchedRecordDeletion *deletion in changes.deletions) {
                [deleted addObject:deletion.recordID.recordName];
            }
            [self report:@{ @"event" : @"fetched", @"records" : records, @"deleted" : deleted }];
            break;
        }
        case CKSyncEngineEventTypeSentDatabaseChanges: {
            CKSyncEngineSentDatabaseChangesEvent *sent = event.sentDatabaseChangesEvent;
            if (sent.savedZones.count > 0) {
                self.zoneKnown = YES;
                [self report:@{ @"event" : @"zoneSaved" }];
                [self requeue];
            }
            for (CKSyncEngineFailedZoneSave *failure in sent.failedZoneSaves) {
                [self report:@{
                    @"event" : @"rejected",
                    @"name" : @"",
                    @"code" : @(failure.error.code)
                }];
            }
            break;
        }
        case CKSyncEngineEventTypeSentRecordZoneChanges: {
            CKSyncEngineSentRecordZoneChangesEvent *sent = event.sentRecordZoneChangesEvent;
            NSMutableArray *records = [NSMutableArray array];
            for (CKRecord *record in sent.savedRecords) {
                [self saved:record];
                [records addObject:[self describe:record]];
            }
            if (records.count > 0) [self report:@{ @"event" : @"saved", @"records" : records }];
            for (CKSyncEngineFailedRecordSave *failure in sent.failedRecordSaves) {
                [self failedToSave:failure.record error:failure.error];
            }
            break;
        }
        case CKSyncEngineEventTypeWillFetchChanges:
        case CKSyncEngineEventTypeWillSendChanges:
            [self report:@{ @"event" : @"busy", @"value" : @YES }];
            break;
        case CKSyncEngineEventTypeDidFetchRecordZoneChanges: {
            NSError *error = event.didFetchRecordZoneChangesEvent.error;
            if (error) [self report:@{ @"event" : @"failed", @"code" : @(error.code) }];
            break;
        }
        case CKSyncEngineEventTypeDidFetchChanges:
            [self report:@{ @"event" : @"busy", @"value" : @NO }];
            break;
        case CKSyncEngineEventTypeDidSendChanges:
            [self report:@{ @"event" : @"busy", @"value" : @NO }];
            break;
        default:
            break;
    }
}

- (CKSyncEngineRecordZoneChangeBatch *)syncEngine:(CKSyncEngine *)engine
             nextRecordZoneChangeBatchForContext:(CKSyncEngineSendChangesContext *)context {
    CKSyncEngineSendChangesScope *scope = context.options.scope;
    NSMutableArray<CKSyncEnginePendingRecordZoneChange *> *changes = [NSMutableArray array];
    NSMutableArray<CKSyncEnginePendingRecordZoneChange *> *obsolete = [NSMutableArray array];
    @synchronized(self) {
        for (CKSyncEnginePendingRecordZoneChange *change in engine.state.pendingRecordZoneChanges) {
            if (!self.queue[change.recordID.recordName]) {
                [obsolete addObject:change];
            } else if ([scope containsPendingRecordZoneChange:change]) {
                [changes addObject:change];
            }
        }
    }
    if (obsolete.count > 0) {
        [engine.state removePendingRecordZoneChanges:obsolete];
        // Some may have been queued again since the check above. The lock is not held while
        // calling the engine, which may be waiting for it.
        NSMutableArray<CKSyncEnginePendingRecordZoneChange *> *again = [NSMutableArray array];
        @synchronized(self) {
            for (CKSyncEnginePendingRecordZoneChange *change in obsolete) {
                if (self.queue[change.recordID.recordName]) [again addObject:change];
            }
        }
        if (again.count > 0) [engine.state addPendingRecordZoneChanges:again];
    }
    if (changes.count == 0) return nil;
    return [[CKSyncEngineRecordZoneChangeBatch alloc]
        initWithPendingChanges:changes
                recordProvider:^CKRecord *(CKRecordID *recordID) { return [self recordForID:recordID]; }];
}

@end

// Guarded by @synchronized(NRSync.class).
static NRSync *current;
// Engines with a lower generation were stopped, even if their start arrives late.
static unsigned long long oldest;
static NRSync *current_sync(void) {
    @synchronized(NRSync.class) {
        return current;
    }
}
// Stops the running engine if it is older than `generation`. Returns whether `next` may start.
static BOOL replace_sync(unsigned long long generation, NRSync *next) {
    NRSync *previous;
    @synchronized(NRSync.class) {
        if (generation < oldest) return NO;
        oldest = generation;
        if (current && current.generation >= generation) return NO;
        previous = current;
        current = next;
    }
    [previous stop];
    return YES;
}

int nr_sync_available(void) { return container_identifier() != nil; }

void nr_sync_start(unsigned long long generation, const char *state, int zone, nr_sync_event event,
                   void *context) {
    @autoreleasepool {
        if (!container_identifier()) return;
        NRSync *sync = [NRSync new];
        sync.generation = generation;
        sync.event = event;
        sync.context = context;
        sync.queue = @{};
        if (!replace_sync(generation, sync)) return;
        [sync startWithState:state ? @(state) : nil zone:zone != 0];
    }
}

// Stops engines with a lower generation.
void nr_sync_stop(unsigned long long generation) {
    @autoreleasepool {
        replace_sync(generation, nil);
    }
}

// Replaces what is waiting to be sent. Takes a JSON object of name to { version, payload, tag }.
void nr_sync_queue(const char *json) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:json length:strlen(json)];
        NSDictionary *queue = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if ([queue isKindOfClass:NSDictionary.class]) [current_sync() replaceQueue:queue];
    }
}

// Fetches and sends at once instead of when the system finds it convenient.
void nr_sync_now(void) {
    @autoreleasepool {
        NRSync *sync = current_sync();
        CKSyncEngine *engine = sync.engine;
        if (!engine) return;
        if (!sync.zoneKnown) [sync createZone];
        [sync requeue];
        void (^finish)(void) = ^{
        };
#if TARGET_OS_IOS
        // This also runs when the app leaves the screen, so ask for a moment to finish.
        UIApplication *app = UIApplication.sharedApplication;
        __block UIBackgroundTaskIdentifier task = UIBackgroundTaskInvalid;
        finish = ^{
            dispatch_async(dispatch_get_main_queue(), ^{
                if (task == UIBackgroundTaskInvalid) return;
                [app endBackgroundTask:task];
                task = UIBackgroundTaskInvalid;
            });
        };
        task = [app beginBackgroundTaskWithExpirationHandler:finish];
#endif
        [engine sendChangesWithCompletionHandler:^(NSError *sendError) {
            [engine fetchChangesWithCompletionHandler:^(NSError *error) {
                if (!error) [sync report:@{ @"event" : @"fetchDone" }];
                NSError *failure = error ?: sendError;
                // Rejected records inside a batch are reported one by one.
                if (failure && failure.code != CKErrorPartialFailure) {
                    [sync report:@{ @"event" : @"failed", @"code" : @(failure.code) }];
                }
                finish();
            }];
        }];
    }
}

// Calls `done` exactly once with 0 or an error code.
void nr_sync_delete(void (*done)(void *context, int code), void *context) {
    @autoreleasepool {
        [container().privateCloudDatabase
            deleteRecordZoneWithID:zone_id()
                 completionHandler:^(CKRecordZoneID *deleted, NSError *error) {
                     BOOL gone = !error || error.code == CKErrorZoneNotFound ||
                                 error.code == CKErrorUserDeletedZone;
                     done(context, gone ? 0 : (int)(error.code ?: -1));
                 }];
    }
}

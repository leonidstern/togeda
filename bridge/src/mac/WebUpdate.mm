#import "WebUpdate.h"

#import <CommonCrypto/CommonDigest.h>

namespace {

constexpr NSTimeInterval kEvery = 60 * 60;
constexpr NSTimeInterval kFirst = 20;
constexpr int kParallel = 4;

NSDictionary* readJSON(NSString* path) {
    NSData* d = [NSData dataWithContentsOfFile:path];
    id j = d ? [NSJSONSerialization JSONObjectWithData:d options:0 error:nil] : nil;
    return [j isKindOfClass:NSDictionary.class] ? j : nil;
}

NSString* str(NSDictionary* d, NSString* k) {
    id v = d[k];
    return [v isKindOfClass:NSString.class] ? v : @"";
}

NSString* sha256(NSData* d) {
    unsigned char h[CC_SHA256_DIGEST_LENGTH];
    CC_SHA256(d.bytes, CC_LONG(d.length), h);
    NSMutableString* s = [NSMutableString stringWithCapacity:64];
    for (unsigned char c : h) [s appendFormat:@"%02x", c];
    return s;
}

// A file path from a manifest: relative, no "..", nothing odd.
bool safeRel(NSString* p) {
    if (p.length == 0 || p.length > 300 || [p hasPrefix:@"/"] || [p containsString:@"\\"] || [p containsString:@"\0"])
        return false;
    for (NSString* part in [p componentsSeparatedByString:@"/"])
        if (part.length == 0 || [part isEqualToString:@".."] || [part isEqualToString:@"."]) return false;
    return true;
}

}  // namespace

@implementation TBWebUpdater {
    NSString* _bundled;
    NSString* _store;
    NSURL* _source;
    NSString* _serving;
    NSString* _ready;  // downloaded, waiting for onReady's taker
    BOOL _busy;
    NSTimer* _timer;
    NSURLSession* _session;
}

- (instancetype)initWithBundled:(NSString*)bundled store:(NSString*)store source:(NSURL*)source {
    if ((self = [super init])) {
        _bundled = bundled;
        _store = store;
        // Files are fetched relative to it, so it ends with "/".
        _source = [source.absoluteString hasSuffix:@"/"] ? source : [NSURL URLWithString:[source.absoluteString stringByAppendingString:@"/"]];
        NSURLSessionConfiguration* cfg = NSURLSessionConfiguration.ephemeralSessionConfiguration;
        cfg.requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData;
        cfg.timeoutIntervalForRequest = 60;
        cfg.HTTPMaximumConnectionsPerHost = kParallel;
        _session = [NSURLSession sessionWithConfiguration:cfg];
    }
    return self;
}

- (NSString*)timeOf:(NSString*)dir {
    return str(readJSON([dir stringByAppendingPathComponent:@"app-files.json"]), @"time");
}

- (NSString*)downloaded {
    NSString* build = str(readJSON([_store stringByAppendingPathComponent:@"current.json"]), @"build");
    if (!safeRel(build)) return nil;
    NSString* dir = [_store stringByAppendingPathComponent:build];
    BOOL complete = [NSFileManager.defaultManager fileExistsAtPath:[dir stringByAppendingPathComponent:@".complete"]];
    return complete ? dir : nil;
}

- (NSString*)bestRoot {
    NSString* d = [self downloaded];
    if (d && [[self timeOf:d] compare:[self timeOf:_bundled]] == NSOrderedDescending) return d;
    return _bundled;
}

- (void)startWithServing:(NSString*)root {
    _serving = root;
    __weak TBWebUpdater* weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(kFirst * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
      [weakSelf checkNow];
    });
    _timer = [NSTimer scheduledTimerWithTimeInterval:kEvery repeats:YES block:^(NSTimer*) { [weakSelf checkNow]; }];
}

- (void)serving:(NSString*)root {
    _serving = root;
    if ([_ready isEqualToString:root]) _ready = nil;
    [self prune];
}

// Builds other than the one served and the one waiting go.
- (void)prune {
    NSFileManager* fm = NSFileManager.defaultManager;
    for (NSString* name in [fm contentsOfDirectoryAtPath:_store error:nil]) {
        NSString* dir = [_store stringByAppendingPathComponent:name];
        BOOL isDir = NO;
        if (![fm fileExistsAtPath:dir isDirectory:&isDir] || !isDir) continue;
        if ([dir isEqualToString:_serving] || [dir isEqualToString:_ready]) continue;
        if ([name hasPrefix:@".tmp-"]) continue;  // a download in progress (checkNow clears the old ones)
        [fm removeItemAtPath:dir error:nil];
    }
}

- (void)checkNow {
    if (_busy || !_serving) return;
    _busy = YES;
    // No download runs now, so a staging folder left by an earlier run is stale.
    for (NSString* name in [NSFileManager.defaultManager contentsOfDirectoryAtPath:_store error:nil])
        if ([name hasPrefix:@".tmp-"]) [NSFileManager.defaultManager removeItemAtPath:[_store stringByAppendingPathComponent:name] error:nil];
    NSString* serving = _serving, *best = _ready ?: _serving;
    NSURL* url = [_source URLByAppendingPathComponent:@"app-files.json"];
    __weak TBWebUpdater* weakSelf = self;
    [[_session dataTaskWithURL:url
             completionHandler:^(NSData* data, NSURLResponse* res, NSError* err) {
               TBWebUpdater* s = weakSelf;
               if (!s) return;
               const NSInteger status = [res isKindOfClass:NSHTTPURLResponse.class] ? ((NSHTTPURLResponse*)res).statusCode : 0;
               id j = data && status == 200 ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
               dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
                 NSString* dir = [j isKindOfClass:NSDictionary.class] ? [s fetch:j serving:serving best:best] : nil;
                 dispatch_async(dispatch_get_main_queue(), ^{
                   s->_busy = NO;
                   if (!dir) return;
                   s->_ready = dir;
                   if (s.onReady) s.onReady(dir, dir.lastPathComponent);
                 });
               });
             }] resume];
}

// Downloads the build `m` lists, unless it's no newer than what's served or
// waiting. Its folder when it's complete, else nil (tried again next time).
- (NSString*)fetch:(NSDictionary*)m serving:(NSString*)serving best:(NSString*)best {
    NSString* build = str(m, @"build"), *time = str(m, @"time");
    NSArray* files = [m[@"files"] isKindOfClass:NSArray.class] ? m[@"files"] : nil;
    if (!safeRel(build) || [build hasPrefix:@"."] || time.length == 0 || files.count == 0) return nil;
    if ([time compare:[self timeOf:best]] != NSOrderedDescending) return nil;
    // Every entry checked before anything is fetched.
    for (NSDictionary* f in files) {
        if (![f isKindOfClass:NSDictionary.class]) return nil;
        const long long n = [f[@"n"] isKindOfClass:NSNumber.class] ? [f[@"n"] longLongValue] : -1;
        if (!safeRel(str(f, @"p")) || str(f, @"h").length != 64 || n < 0 || n > (256ll << 20)) return nil;
    }

    NSFileManager* fm = NSFileManager.defaultManager;
    [fm createDirectoryAtPath:_store withIntermediateDirectories:YES attributes:nil error:nil];
    NSString* tmp = [_store stringByAppendingPathComponent:[@".tmp-" stringByAppendingString:build]];
    [fm removeItemAtPath:tmp error:nil];

    // What the served build already has, by path and hash: copied, not downloaded.
    NSMutableDictionary<NSString*, NSString*>* have = [NSMutableDictionary new];
    NSDictionary* served = readJSON([serving stringByAppendingPathComponent:@"app-files.json"]);
    for (NSDictionary* f in [served[@"files"] isKindOfClass:NSArray.class] ? served[@"files"] : @[])
        if ([f isKindOfClass:NSDictionary.class]) have[str(f, @"p")] = str(f, @"h");

    __block BOOL ok = YES;
    dispatch_group_t group = dispatch_group_create();
    dispatch_semaphore_t slots = dispatch_semaphore_create(kParallel);
    NSLock* lock = [NSLock new];
    for (NSDictionary* f in files) {
        NSString* p = str(f, @"p"), *h = str(f, @"h");
        const long long n = [f[@"n"] longLongValue];
        NSString* dest = [tmp stringByAppendingPathComponent:p];
        [fm createDirectoryAtPath:dest.stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
        if ([have[p] isEqualToString:h] &&
            [fm copyItemAtPath:[serving stringByAppendingPathComponent:p] toPath:dest error:nil]) {
            // The old manifest's word isn't enough: the copy must be what the new manifest lists.
            NSData* copy = [NSData dataWithContentsOfFile:dest];
            if (copy && (long long)copy.length == n && [sha256(copy) isEqualToString:h]) continue;  // same file (APFS clones it)
            [fm removeItemAtPath:dest error:nil];  // damaged: downloaded below
        }
        dispatch_semaphore_wait(slots, DISPATCH_TIME_FOREVER);
        dispatch_group_enter(group);
        NSURL* url = [NSURL URLWithString:[p stringByAddingPercentEncodingWithAllowedCharacters:NSCharacterSet.URLPathAllowedCharacterSet]
                            relativeToURL:_source];  // ends with "/"
        [[_session dataTaskWithURL:url
                 completionHandler:^(NSData* data, NSURLResponse* res, NSError*) {
                   const NSInteger status = [res isKindOfClass:NSHTTPURLResponse.class] ? ((NSHTTPURLResponse*)res).statusCode : 0;
                   const bool good = status == 200 && data && (long long)data.length == n &&
                                     [sha256(data) isEqualToString:h] && [data writeToFile:dest atomically:NO];
                   if (!good) {
                       [lock lock];
                       ok = NO;
                       [lock unlock];
                   }
                   dispatch_semaphore_signal(slots);
                   dispatch_group_leave(group);
                 }] resume];
    }
    dispatch_group_wait(group, DISPATCH_TIME_FOREVER);
    if (!ok) {
        [fm removeItemAtPath:tmp error:nil];
        return nil;
    }
    NSData* manifest = [NSJSONSerialization dataWithJSONObject:m options:0 error:nil];
    if (!manifest || ![manifest writeToFile:[tmp stringByAppendingPathComponent:@"app-files.json"] atomically:YES] ||
        ![[NSData data] writeToFile:[tmp stringByAppendingPathComponent:@".complete"] atomically:YES]) {
        [fm removeItemAtPath:tmp error:nil];  // nothing published, tried again next time
        return nil;
    }
    NSString* dir = [_store stringByAppendingPathComponent:build];
    if ([dir isEqualToString:serving]) {  // already served: nothing new
        [fm removeItemAtPath:tmp error:nil];
        return nil;
    }
    // Into place without losing a complete build of the same name before the new one stands.
    const BOOL existed = [fm fileExistsAtPath:dir];
    const BOOL placed = existed
                            ? [fm replaceItemAtURL:[NSURL fileURLWithPath:dir] withItemAtURL:[NSURL fileURLWithPath:tmp]
                                    backupItemName:nil options:0 resultingItemURL:nil error:nil]
                            : [fm moveItemAtPath:tmp toPath:dir error:nil];
    if (!placed) {
        [fm removeItemAtPath:tmp error:nil];
        return nil;
    }
    // The pointer last: the build counts as downloaded only once it's written.
    NSData* pointer = [NSJSONSerialization dataWithJSONObject:@{@"build" : build, @"time" : time} options:0 error:nil];
    if (!pointer || ![pointer writeToFile:[_store stringByAppendingPathComponent:@"current.json"] atomically:YES]) {
        if (!existed) [fm removeItemAtPath:dir error:nil];  // a later check starts again; the last pointer and its build stay
        return nil;
    }
    return dir;
}

@end

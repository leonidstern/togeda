#import "Http.h"

#import <Foundation/Foundation.h>

#include <fstream>
#include <map>
#include <mutex>

// Upload progress per task: NSURLSession tells its delegate, even for tasks
// with a completion handler.
@interface TBHttpProgress : NSObject <NSURLSessionTaskDelegate>
- (void)watch:(NSURLSessionTask*)task with:(std::function<void(uint64_t)>)progress;
- (void)forget:(NSURLSessionTask*)task;
@end

@implementation TBHttpProgress {
    std::mutex _mu;
    std::map<NSUInteger, std::function<void(uint64_t)>> _progress;
}
- (void)watch:(NSURLSessionTask*)task with:(std::function<void(uint64_t)>)progress {
    std::lock_guard lock(_mu);
    if (progress) _progress[task.taskIdentifier] = std::move(progress);
}
- (void)forget:(NSURLSessionTask*)task {
    std::lock_guard lock(_mu);
    _progress.erase(task.taskIdentifier);
}
- (void)URLSession:(NSURLSession*)session
                        task:(NSURLSessionTask*)task
             didSendBodyData:(int64_t)bytesSent
              totalBytesSent:(int64_t)totalBytesSent
    totalBytesExpectedToSend:(int64_t)totalBytesExpectedToSend {
    std::function<void(uint64_t)> f;
    {
        std::lock_guard lock(_mu);
        const auto it = _progress.find(task.taskIdentifier);
        if (it != _progress.end()) f = it->second;
    }
    if (f) f(uint64_t(totalBytesSent));
}
@end

namespace bridge {

namespace {
NSURLSession* session(TBHttpProgress* __strong* delegateOut) {
    static TBHttpProgress* delegate = [TBHttpProgress new];
    static NSURLSession* s = [] {
        NSURLSessionConfiguration* cfg = NSURLSessionConfiguration.ephemeralSessionConfiguration;
        cfg.requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData;
        cfg.timeoutIntervalForRequest = 60;
        // Low Data Mode: originals wait. Refusing constrained networks alone fails the task;
        // waiting for connectivity makes it hold until a suitable interface is there (the
        // 60 s above counts from when it is, and the caller's cancel still stops the wait).
        cfg.allowsConstrainedNetworkAccess = NO;
        cfg.waitsForConnectivity = YES;
        cfg.HTTPMaximumConnectionsPerHost = 2;
        return [NSURLSession sessionWithConfiguration:cfg delegate:delegate delegateQueue:nil];
    }();
    *delegateOut = delegate;
    return s;
}
}  // namespace

HttpResult macHttp(const HttpRequest& r) {
    HttpResult res;
    @autoreleasepool {
        NSURL* url = [NSURL URLWithString:[NSString stringWithUTF8String:r.url.c_str()]];
        if (!url) return res.error = "bad address", res;
        NSMutableURLRequest* req = [NSMutableURLRequest requestWithURL:url];
        req.HTTPMethod = [NSString stringWithUTF8String:r.method.c_str()];
        for (const auto& [k, v] : r.headers)
            [req setValue:[NSString stringWithUTF8String:v.c_str()] forHTTPHeaderField:[NSString stringWithUTF8String:k.c_str()]];
        NSData* body = nil;
        if (r.file.empty()) {
            body = [NSData dataWithBytes:r.body.data() length:r.body.size()];
        } else {
            // A part of at most 16 MB (a single PUT or one multipart part): read it.
            std::string bytes(size_t(r.length), '\0');
            std::ifstream in(r.file, std::ios::binary);
            in.seekg(std::streamoff(r.offset));
            in.read(bytes.data(), std::streamsize(bytes.size()));
            if (uint64_t(in.gcount()) != r.length) return res.error = "the file can't be read", res;
            body = [NSData dataWithBytes:bytes.data() length:bytes.size()];
        }
        TBHttpProgress* delegate = nil;
        NSURLSession* s = session(&delegate);
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block NSInteger status = 0;
        __block NSData* got = nil;
        __block NSString* error = nil;
        NSURLSessionUploadTask* task =
            [s uploadTaskWithRequest:req
                            fromData:body
                   completionHandler:^(NSData* data, NSURLResponse* response, NSError* err) {
                     if ([response isKindOfClass:NSHTTPURLResponse.class]) status = ((NSHTTPURLResponse*)response).statusCode;
                     got = data;
                     if (err) error = err.localizedDescription;
                     dispatch_semaphore_signal(done);
                   }];
        [delegate watch:task with:r.progress];
        [task resume];
        // Waits in short steps so a quitting app cancels it.
        while (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 250 * NSEC_PER_MSEC)) != 0)
            if (r.cancel && r.cancel->load()) [task cancel];
        [delegate forget:task];
        res.status = int(status);
        if (got) res.body.assign(static_cast<const char*>(got.bytes), got.length);
        if (error) res.error = error.UTF8String;  // also with a status: headers, then the transfer failed
    }
    return res;
}

}  // namespace bridge

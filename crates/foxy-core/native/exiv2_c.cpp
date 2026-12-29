#include <exiv2/exiv2.hpp>
#if __has_include(<libraw/libraw.h>)
#include <libraw/libraw.h>
#define FOXY_HAS_LIBRAW
#endif

#include <cstring>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <string>
#include <vector>

#ifdef _WIN32
#define FOXY_EXPORT extern "C" __declspec(dllexport)
#else
#define FOXY_EXPORT extern "C"
#endif

struct FoxyMeta {
    int orientation;
    char make[128];
    char model[128];
    char lens[128];
    char datetime[64];
    char exposure[64];
    char fnumber[64];
    char iso[32];
    char focal[64];
    int has_gps;
    double latitude;
    double longitude;
};

// exiv2's XMP toolkit is not safe to use from several threads at once.
static std::mutex lock;

static std::filesystem::path native_path(const char *utf8)
{
    return std::filesystem::u8path(utf8);
}

static bool gps(const Exiv2::ExifData &exif, const char *key, const char *ref_key, char negative, double &out)
{
    auto it = exif.findKey(Exiv2::ExifKey(key));
    auto ref = exif.findKey(Exiv2::ExifKey(ref_key));
    if (it == exif.end() || ref == exif.end() || it->count() < 3)
        return false;
    out = it->toFloat(0) + it->toFloat(1) / 60.0 + it->toFloat(2) / 3600.0;
    const std::string r = ref->toString();
    if (!r.empty() && r[0] == negative)
        out = -out;
    return true;
}

static void copy_field(char *dst, size_t n, const std::string &src)
{
    if (n == 0)
        return;
    std::strncpy(dst, src.c_str(), n - 1);
    dst[n - 1] = 0;
}

static std::vector<unsigned char> read_all(const char *path)
{
    std::ifstream in(native_path(path), std::ios::binary);
    if (!in)
        return {};
    return std::vector<unsigned char>((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
}

FOXY_EXPORT int foxy_exiv2_read2(const char *path, FoxyMeta *out)
{
    if (!path || !out)
        return 1;
    std::memset(out, 0, sizeof(*out));
    out->orientation = 1;
    std::lock_guard<std::mutex> guard(lock);
    try {
        auto bytes = read_all(path);
        if (bytes.empty())
            return 2;
        auto image = Exiv2::ImageFactory::open(bytes.data(), bytes.size());
        if (!image)
            return 3;
        image->readMetadata();
        const Exiv2::ExifData &exif = image->exifData();
        if (auto it = Exiv2::orientation(exif); it != exif.end()) {
            const long o = static_cast<long>(it->toInt64());
            if (o >= 1 && o <= 8)
                out->orientation = static_cast<int>(o);
        }
        if (auto it = Exiv2::make(exif); it != exif.end())
            copy_field(out->make, sizeof(out->make), it->toString());
        if (auto it = Exiv2::model(exif); it != exif.end())
            copy_field(out->model, sizeof(out->model), it->toString());
        if (auto it = Exiv2::lensName(exif); it != exif.end())
            copy_field(out->lens, sizeof(out->lens), it->toString());
        if (auto it = Exiv2::dateTimeOriginal(exif); it != exif.end())
            copy_field(out->datetime, sizeof(out->datetime), it->toString());
        if (auto it = Exiv2::exposureTime(exif); it != exif.end())
            copy_field(out->exposure, sizeof(out->exposure), it->toString());
        if (auto it = Exiv2::fNumber(exif); it != exif.end())
            copy_field(out->fnumber, sizeof(out->fnumber), it->toString());
        if (auto it = Exiv2::isoSpeed(exif); it != exif.end())
            copy_field(out->iso, sizeof(out->iso), it->toString());
        if (auto it = Exiv2::focalLength(exif); it != exif.end())
            copy_field(out->focal, sizeof(out->focal), it->toString());
        out->has_gps = gps(exif, "Exif.GPSInfo.GPSLatitude", "Exif.GPSInfo.GPSLatitudeRef", 'S', out->latitude)
            && gps(exif, "Exif.GPSInfo.GPSLongitude", "Exif.GPSInfo.GPSLongitudeRef", 'W', out->longitude);
        return 0;
    } catch (...) {
        return 4;
    }
}

static bool exif_tag_travels(const Exiv2::Exifdatum &d)
{
    const std::string group = d.groupName();
    const std::string name = d.tagName();
    if (group == "Photo") {
        return name != "MakerNote" && name != "InteroperabilityTag" && name != "PixelXDimension"
            && name != "PixelYDimension";
    }
    if (group == "GPSInfo" || group == "Iop")
        return true;
    if (group == "Image") {
        static const char *const keep[] = {"Make", "Model", "Software", "DateTime", "Artist", "Copyright",
                                           "ImageDescription", "XResolution", "YResolution", "ResolutionUnit"};
        for (const char *k : keep) {
            if (name == k)
                return true;
        }
    }
    return false;
}

#ifdef FOXY_HAS_LIBRAW
// LibRaw's C API has no setters for these two; only the header's layout is needed here.
// Returns LibRaw's flip code, which its C API does not expose either.
FOXY_EXPORT int foxy_raw_setup2(void *handle, int half_size)
{
    auto *raw = static_cast<libraw_data_t *>(handle);
    raw->params.use_camera_wb = 1;
    raw->params.half_size = half_size;
    return raw->sizes.flip;
}
#endif

FOXY_EXPORT int foxy_exiv2_copy(const char *src_path, const char *dst_path)
{
    if (!src_path || !dst_path)
        return 1;
    std::lock_guard<std::mutex> guard(lock);
    try {
        auto src_bytes = read_all(src_path);
        auto dst_bytes = read_all(dst_path);
        if (src_bytes.empty() || dst_bytes.empty())
            return 2;
        auto src = Exiv2::ImageFactory::open(src_bytes.data(), src_bytes.size());
        auto dst = Exiv2::ImageFactory::open(dst_bytes.data(), dst_bytes.size());
        if (!src || !dst)
            return 3;
        src->readMetadata();
        dst->readMetadata();

        Exiv2::ExifData exif;
        for (const Exiv2::Exifdatum &d : src->exifData()) {
            if (exif_tag_travels(d))
                exif.add(d);
        }
        if (!exif.empty()) {
            exif["Exif.Image.Orientation"] = static_cast<uint16_t>(1);
            exif["Exif.Photo.PixelXDimension"] = static_cast<uint32_t>(dst->pixelWidth());
            exif["Exif.Photo.PixelYDimension"] = static_cast<uint32_t>(dst->pixelHeight());
            dst->setExifData(exif);
        }

        Exiv2::XmpData xmp = src->xmpData();
        for (const char *key : {"Xmp.tiff.Orientation", "Xmp.tiff.ImageWidth", "Xmp.tiff.ImageLength",
                                "Xmp.exif.PixelXDimension", "Xmp.exif.PixelYDimension"}) {
            auto it = xmp.findKey(Exiv2::XmpKey(key));
            if (it != xmp.end())
                xmp.erase(it);
        }
        if (!xmp.empty())
            dst->setXmpData(xmp);
        if (!src->iptcData().empty())
            dst->setIptcData(src->iptcData());

        dst->writeMetadata();
        Exiv2::BasicIo &io = dst->io();
        io.seek(0, Exiv2::BasicIo::beg);
        std::vector<unsigned char> out(io.size());
        io.read(out.data(), out.size());
        if (out.empty())
            return 5;
        std::ofstream file(native_path(dst_path), std::ios::binary | std::ios::trunc);
        if (!file)
            return 5;
        file.write(reinterpret_cast<const char *>(out.data()), static_cast<std::streamsize>(out.size()));
        file.close();
        return file ? 0 : 5;
    } catch (...) {
        return 4;
    }
}

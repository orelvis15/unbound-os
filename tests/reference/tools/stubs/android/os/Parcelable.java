package android.os;

/**
 * Sustituto de android.os.Parcelable para ejecutar runtime 1.13.0 en la JVM
 * (scroll-golden.sh): {@code mutableStateOf} crea un estado que lo implementa,
 * aunque nunca se serializa.
 */
public interface Parcelable {
    int describeContents();

    void writeToParcel(Parcel dest, int flags);

    interface Creator<T> {
        T createFromParcel(Parcel source);

        T[] newArray(int size);
    }

    interface ClassLoaderCreator<T> extends Creator<T> {
        T createFromParcel(Parcel source, ClassLoader loader);
    }
}
